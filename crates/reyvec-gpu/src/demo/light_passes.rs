//! Проходы 2D-света: поле расстояний сцены, свечение, свет.
//!
//! Часть `Demo` (шаг Д.8, `docs/engine-modules.md`): функции те же, что были в одном
//! файле кадра, разложены по проходам.

use super::*;

impl Demo {
    /// Проходы поля расстояний сцены «свет» (4.2): «маска» рисует фигуры, отбрасывающие
    /// тень, в уменьшенном разрешении (SDF-фигуры сцены и силуэты слоёв `shadows` из их
    /// готовых картинок); «поле» строит из неё расстояния jump flooding.
    /// Возвращает картинку поля (расстояние со знаком в единицах сцены).
    pub(super) fn add_field_passes<'a>(
        &'a self,
        graph: &mut RenderGraph<'a>,
        bindless: &'a Bindless,
        frame: FrameData,
        shadows: Vec<LayerImage>,
    ) -> ImageHandle {
        let layout = bindless.pipeline_layout;
        let size = field_size(frame.extent, self.light2d.field_downscale);
        let mask = graph.create("маска теней", size, field_format("light_mask"));
        let seeds = [
            graph.create("семена поля", size, field_format("jfa_seed")),
            graph.create("семена поля", size, field_format("jfa_seed")),
        ];
        let field = graph.create("поле расстояний", size, field_format("jfa_field"));
        let camera = self.vector2d.camera;
        // Одна команда рисования на весь экран: треугольник, без буферов.
        let draw =
            move |p: &PassContext, target: ImageHandle, pipeline: vk::Pipeline, push: &[u8]| {
                let (d, cmd) = (p.device, p.cmd);
                // SAFETY: граф перевёл цель в раскладку рисования, а прочитанные картинки — в
                // чтение; конвейер жив, пока кадр рисуется.
                unsafe {
                    begin_color_pass(d, cmd, p.view(target), size);
                    bindless.bind(d, cmd);
                    d.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, pipeline);
                    d.cmd_push_constants(cmd, layout, vk::ShaderStageFlags::ALL, 0, push);
                    d.cmd_draw(cmd, 3, 1, 0, 0);
                    d.cmd_end_rendering(cmd);
                }
            };
        let downscale = self.light2d.field_downscale;
        let mut uses = vec![(mask, Access::ColorAttachment)];
        uses.extend(shadows.iter().map(|l| (l.image, Access::Sampled)));
        graph.add_pass("маска", &uses, move |p| {
            let push = sdf_push(frame.time, frame.extent, camera, None, false, false, false);
            let (d, cmd) = (p.device, p.cmd);
            // SAFETY: граф перевёл маску в раскладку рисования, а картинки слоёв (уже
            // нарисованные) в чтение; конвейеры живы, пока кадр рисуется.
            unsafe {
                // Очистка нулём: «ничего не закрыто». Цвет фона кадра (не ноль) сделал бы
                // каждую точку маски чуть закрытой, то есть краем, и поле стало бы почти
                // нулевым везде (так было в сцене «слизь и магия», где маску не
                // перекрывают SDF-фигуры сцены «свет»).
                begin_color_pass_with(d, cmd, p.view(mask), size, [0.0; 4]);
                bindless.bind(d, cmd);
                // Сначала SDF-фигуры сцены на всю маску (в сценах «слизь и магия» и «лаборатория мага» их нет,
                // маска просто очищена), потом SDF-объекты и силуэты слоёв поверх.
                if frame.scene.has_demo_shapes() {
                    d.cmd_bind_pipeline(
                        cmd,
                        vk::PipelineBindPoint::GRAPHICS,
                        self.light2d.field.mask,
                    );
                    d.cmd_push_constants(cmd, layout, vk::ShaderStageFlags::ALL, 0, &push[..24]);
                    d.cmd_draw(cmd, 3, 1, 0, 0);
                }
                if frame.object_count > 0 {
                    let push = object_push(frame, camera, 1);
                    d.cmd_bind_pipeline(
                        cmd,
                        vk::PipelineBindPoint::GRAPHICS,
                        self.light2d.object_mask,
                    );
                    d.cmd_push_constants(cmd, layout, vk::ShaderStageFlags::ALL, 0, &push);
                    d.cmd_draw(cmd, 6, frame.object_count, 0, 0);
                }
                if !shadows.is_empty() {
                    d.cmd_bind_pipeline(
                        cmd,
                        vk::PipelineBindPoint::GRAPHICS,
                        self.light2d.field.mask_layer,
                    );
                }
                for l in &shadows {
                    let mut push = [0u8; 24];
                    push[..4].copy_from_slice(&p.texture(l.image).to_ne_bytes());
                    push[4..8].copy_from_slice(&(downscale as f32).to_ne_bytes());
                    push[8..12].copy_from_slice(&l.rect.offset.x.to_ne_bytes());
                    push[12..16].copy_from_slice(&l.rect.offset.y.to_ne_bytes());
                    push[16..20].copy_from_slice(&(l.rect.extent.width as f32).to_ne_bytes());
                    push[20..].copy_from_slice(&(l.rect.extent.height as f32).to_ne_bytes());
                    d.cmd_set_scissor(cmd, 0, &[mask_rect(l.rect, downscale, size)]);
                    d.cmd_push_constants(cmd, layout, vk::ShaderStageFlags::ALL, 0, &push);
                    d.cmd_draw(cmd, 3, 1, 0, 0);
                }
                d.cmd_end_rendering(cmd);
            }
        });
        graph.add_pass(
            "поле",
            &[(mask, Access::Sampled), (seeds[0], Access::ColorAttachment)],
            move |p| {
                draw(
                    p,
                    seeds[0],
                    self.light2d.field.seed,
                    &p.texture(mask).to_ne_bytes(),
                );
            },
        );
        let mut current = 0;
        for step in jfa_steps(size) {
            let (src, dst) = (seeds[current], seeds[1 - current]);
            graph.add_pass(
                "поле",
                &[(src, Access::Sampled), (dst, Access::ColorAttachment)],
                move |p| {
                    let mut push = [0u8; 8];
                    push[..4].copy_from_slice(&p.texture(src).to_ne_bytes());
                    push[4..].copy_from_slice(&step.to_ne_bytes());
                    draw(p, dst, self.light2d.field.step, &push);
                },
            );
            current = 1 - current;
        }
        let last = seeds[current];
        // Сколько единиц сцены в пикселе поля: высота экрана — 2 единицы при приближении 1.
        let scene_per_pixel = 2.0 / (size.height as f32 * camera.zoom as f32);
        graph.add_pass(
            "поле",
            &[
                (last, Access::Sampled),
                (mask, Access::Sampled),
                (field, Access::ColorAttachment),
            ],
            move |p| {
                let mut push = [0u8; 12];
                push[..4].copy_from_slice(&p.texture(last).to_ne_bytes());
                push[4..8].copy_from_slice(&p.texture(mask).to_ne_bytes());
                push[8..].copy_from_slice(&scene_per_pixel.to_ne_bytes());
                draw(p, field, self.light2d.field.field, &push);
            },
        );
        field
    }

    /// Проход «свет» сцены «лампы и тени» (4.3): в разрешении поля для каждой точки
    /// складывает свет всех источников с мягкими тенями по полю `field`. Возвращает
    /// картинку света, на которую «вывод» умножает кадр.
    /// Проходы свечения (4.4): «свечение» уменьшает освещённый кадр цепочкой картинок
    /// (половина кадра, четверть, … до [`BLOOM_LEVELS`] ступеней), оставляя только то,
    /// что ярче [`GLOW_THRESHOLD`], и собирает цепочку обратно с размытием. Возвращает
    /// картинку в половину кадра, которую вывод добавляет к кадру.
    pub(super) fn add_bloom_passes<'a>(
        &'a self,
        graph: &mut RenderGraph<'a>,
        bindless: &'a Bindless,
        frame: FrameData,
        scene: ImageHandle,
        light: Option<ImageHandle>,
    ) -> ImageHandle {
        let layout = bindless.pipeline_layout;
        let sizes = bloom_sizes(frame.extent);
        let down: Vec<ImageHandle> = sizes
            .iter()
            .map(|&size| graph.create("свечение вниз", size, BLOOM_FORMAT))
            .collect();
        let draw = move |p: &PassContext,
                         target: ImageHandle,
                         size: vk::Extent2D,
                         pipeline: vk::Pipeline,
                         push: &[u8]| {
            let (d, cmd) = (p.device, p.cmd);
            // SAFETY: граф перевёл цель в раскладку рисования, а прочитанные картинки — в
            // чтение; конвейер жив, пока кадр рисуется.
            unsafe {
                begin_color_pass(d, cmd, p.view(target), size);
                bindless.bind(d, cmd);
                d.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, pipeline);
                d.cmd_push_constants(cmd, layout, vk::ShaderStageFlags::ALL, 0, push);
                d.cmd_draw(cmd, 3, 1, 0, 0);
                d.cmd_end_rendering(cmd);
            }
        };
        let texel = |size: vk::Extent2D| [1.0 / size.width as f32, 1.0 / size.height as f32];
        for (i, &size) in sizes.iter().enumerate() {
            let target = down[i];
            let source = if i == 0 { scene } else { down[i - 1] };
            let mut uses = vec![(source, Access::Sampled), (target, Access::ColorAttachment)];
            if let (0, Some(light)) = (i, light) {
                uses.push((light, Access::Sampled));
            }
            let pipeline = self.light2d.bloom_down;
            graph.add_pass("свечение", &uses, move |p| {
                let mut push = [0u8; 24];
                push[..4].copy_from_slice(&p.texture(source).to_ne_bytes());
                if let (0, Some(light)) = (i, light) {
                    push[4..8].copy_from_slice(&p.texture(light).to_ne_bytes());
                }
                // Шаг: 0 — кадр со светом, 1 — уменьшение, 2 — кадр без картинки света.
                let mode = match (i, light) {
                    (0, Some(_)) => 0u32,
                    (0, None) => 2,
                    _ => 1,
                };
                push[8..12].copy_from_slice(&mode.to_ne_bytes());
                push[12..16].copy_from_slice(&GLOW_THRESHOLD.to_ne_bytes());
                let t = texel(size);
                push[16..20].copy_from_slice(&t[0].to_ne_bytes());
                push[20..24].copy_from_slice(&t[1].to_ne_bytes());
                draw(p, target, size, pipeline, &push);
            });
        }
        // Обратно: каждая ступень = своя картинка шага вниз + растянутая ступень меньше.
        let mut small = down[down.len() - 1];
        for i in (0..sizes.len() - 1).rev() {
            let size = sizes[i];
            let same = down[i];
            let target = graph.create("свечение вверх", size, BLOOM_FORMAT);
            let pipeline = self.light2d.bloom_up;
            let from = small;
            graph.add_pass(
                "свечение",
                &[
                    (from, Access::Sampled),
                    (same, Access::Sampled),
                    (target, Access::ColorAttachment),
                ],
                move |p| {
                    let mut push = [0u8; 16];
                    push[..4].copy_from_slice(&p.texture(from).to_ne_bytes());
                    push[4..8].copy_from_slice(&p.texture(same).to_ne_bytes());
                    let t = texel(size);
                    push[8..12].copy_from_slice(&t[0].to_ne_bytes());
                    push[12..16].copy_from_slice(&t[1].to_ne_bytes());
                    draw(p, target, size, pipeline, &push);
                },
            );
            small = target;
        }
        small
    }

    pub(super) fn add_light_pass<'a>(
        &'a self,
        graph: &mut RenderGraph<'a>,
        bindless: &'a Bindless,
        frame: FrameData,
        field: ImageHandle,
    ) -> ImageHandle {
        let layout = bindless.pipeline_layout;
        // Свет мельче кадра вдвое на любой видеокарте, даже если поле мельче: при
        // растяжении из четверти кадра резкие края теней шли лесенкой (узкое место 5).
        let size = field_size(frame.extent, LIGHT_DOWNSCALE);
        let light = graph.create("свет", size, LIGHT_FORMAT);
        let camera = self.vector2d.camera;
        graph.add_pass(
            "свет",
            &[(field, Access::Sampled), (light, Access::ColorAttachment)],
            move |p| {
                let mut push = [0u8; 48];
                push[..8].copy_from_slice(&frame.lights_address.to_ne_bytes());
                push[8..12].copy_from_slice(&frame.light_count.to_ne_bytes());
                push[12..16].copy_from_slice(&p.texture(field).to_ne_bytes());
                let values = [
                    camera.center.x as f32,
                    camera.center.y as f32,
                    frame.aspect,
                    camera.zoom as f32,
                    frame.ambient[0],
                    frame.ambient[1],
                    frame.ambient[2],
                ];
                for (i, v) in values.into_iter().enumerate() {
                    push[16 + 4 * i..20 + 4 * i].copy_from_slice(&v.to_ne_bytes());
                }
                let (d, cmd) = (p.device, p.cmd);
                // SAFETY: граф перевёл поле в чтение, а картинку света в цель рисования;
                // буфер источников этого кадра жив, пока кадр рисуется.
                unsafe {
                    begin_color_pass(d, cmd, p.view(light), size);
                    bindless.bind(d, cmd);
                    d.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, self.light2d.light);
                    d.cmd_push_constants(cmd, layout, vk::ShaderStageFlags::ALL, 0, &push);
                    d.cmd_draw(cmd, 3, 1, 0, 0);
                    d.cmd_end_rendering(cmd);
                }
            },
        );
        light
    }
}
