use matsynth::rng::Rng;
use matsynth::solid::{At, Face, Matter, look};
use wgpu::util::DeviceExt;
// 6000 points of every material, like Matsynth's own tests/solid_gpu.rs.
const N: usize = 6000;
fn points(m: Matter) -> Vec<At> {
    let mut r = Rng::new(m.id() as u64 + 5);
    (0..N)
        .map(|i| {
            let half = [0.6, r.range(0.04, 0.12), r.range(0.004, 0.02)];
            let (axis, sign) = (i % 3, if r.f() < 0.8 { 1.0 } else { -1.0 });
            let mut p: [f32; 3] = std::array::from_fn(|k| r.range(-1.0, 1.0) * half[k]);
            let mut n = [0.0; 3];
            p[axis] = sign * half[axis];
            n[axis] = sign;
            let state = i % 5;
            At {
                p,
                n,
                half,
                seed: (r.f() * 9000.0) as u32,
                px: [0.0001, 0.0004, 0.002][i % 7 % 3],
                face: [Face::Finished, Face::Finished, Face::Sawn, Face::Broken][i % 4],
                tint: None,
                burn: if state == 3 { r.f() } else { 0.0 },
                wet: if state == 4 { r.f() } else { 0.0 },
                wear: if state >= 2 { r.f() } else { 0.0 },
            }
        })
        .collect()
}

/// Runs a compute shader over the bytes of its binding 0 and gives back binding 1.
struct Card {
    device: wgpu::Device,
    queue: wgpu::Queue,
    pipe: wgpu::ComputePipeline,
}

impl Card {
    fn new(spv: &[u8], wgsl: bool) -> Self {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default())).expect("adapter");
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor { required_features: wgpu::Features::PASSTHROUGH_SHADERS, ..Default::default() })).expect("device");
        let words: Vec<u32> = spv.chunks_exact(4).map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
        let module = if wgsl {
            device.create_shader_module(wgpu::ShaderModuleDescriptor { label: None, source: wgpu::ShaderSource::Wgsl(std::str::from_utf8(spv).unwrap().into()) })
        } else {
            unsafe { device.create_shader_module_passthrough(wgpu::ShaderModuleDescriptorPassthrough { spirv: Some(words.into()), entry_points: std::borrow::Cow::Owned(vec![wgpu::PassthroughShaderEntryPoint { name: "main".into(), workgroup_size: (64, 1, 1) }]), ..Default::default() }) }
        };
        let entry = |b: u32, ro: bool| wgpu::BindGroupLayoutEntry { binding: b, visibility: wgpu::ShaderStages::COMPUTE, ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Storage { read_only: ro }, has_dynamic_offset: false, min_binding_size: None }, count: None };
        let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: None, entries: &[entry(0, true), entry(1, false)] });
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: None, bind_group_layouts: &[Some(&bgl)], immediate_size: 0 });
        let pipe = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor { label: None, layout: Some(&pl), module: &module, entry_point: Some("main"), compilation_options: Default::default(), cache: None });
        eprintln!("pipe ok"); Self { device, queue, pipe }
    }

    fn run(&self, points: &[u8], size: u64) -> Vec<f32> {
        let device = &self.device;
        let input = device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: None, contents: points, usage: wgpu::BufferUsages::STORAGE });
        let buf = |usage| device.create_buffer(&wgpu::BufferDescriptor { label: None, size, usage, mapped_at_creation: false });
        let out = buf(wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC);
        let back = buf(wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ);
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &self.pipe.get_bind_group_layout(0),
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: input.as_entire_binding() }, wgpu::BindGroupEntry { binding: 1, resource: out.as_entire_binding() }],
        });
        let mut enc = device.create_command_encoder(&Default::default());
        {
            let mut pass = enc.begin_compute_pass(&Default::default());
            pass.set_pipeline(&self.pipe);
            pass.set_bind_group(0, &bind, &[]);
            pass.dispatch_workgroups(N.div_ceil(64) as u32, 1, 1);
        }
        enc.copy_buffer_to_buffer(&out, 0, &back, 0, size);
        self.queue.submit([enc.finish()]);
        back.slice(..).map_async(wgpu::MapMode::Read, |r| r.expect("map"));
        device.poll(wgpu::PollType::wait_indefinitely()).expect("poll");
        let data = back.slice(..).get_mapped_range().expect("mapped").to_vec();
        data.chunks_exact(4).map(|c| f32::from_ne_bytes([c[0], c[1], c[2], c[3]])).collect()
    }
}

/// Земля (Мт.5): точки как в tests/earth.rs Matsynth.
fn earth(card: &Card) {
    use matsynth::earth::{Earth, Here, look};
    let mut bad = Vec::new();
    for &e in Earth::ALL {
        let mut r = Rng::new(e.id() as u64 + 11);
        let at: Vec<Here> = (0..N)
            .map(|i| {
                let n = [[0.0, 1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, -1.0], [0.6, 0.8, 0.0]][i % 4];
                Here {
                    p: [r.range(-40.0, 40.0), r.range(-1.0, 1.0), r.range(-40.0, 40.0)],
                    n,
                    deep: r.range(-0.2, 1.0),
                    px: r.range(0.0002, 0.02),
                    loose: r.range(-20.0, 40.0).max(0.0),
                    sat: r.f(),
                    film: r.range(-0.02, 0.02).max(0.0),
                    wear: r.f(),
                    cover: r.f(),
                }
            })
            .collect();
        let mut bytes: Vec<u8> = Vec::with_capacity(N * 64);
        for a in &at {
            let f = |v: f32| v.to_ne_bytes();
            a.p.iter().chain(&[a.deep]).chain(&a.n).chain(&[a.px]).for_each(|v| bytes.extend(f(*v)));
            bytes.extend(e.id().to_ne_bytes());
            for v in [a.loose, a.sat, a.film, a.wear, a.cover, 0.0, 0.0] {
                bytes.extend(f(v));
            }
        }
        assert_eq!(bytes.len(), N * 64);
        // vec3 albedo, rough, vec3 normal, height -> 32 bytes
        let v = card.run(&bytes, (N * 32) as u64);
        let (mut mean, mut off, mut tilt) = (0.0f64, 0usize, 0usize);
        for (a, g) in at.iter().zip(v.chunks_exact(8)) {
            let c = look(e, a);
            let d = (0..3).map(|k| (c.albedo[k] - g[k]).abs()).fold((c.rough - g[3]).abs(), f32::max);
            let dn = (0..3).map(|k| (c.normal[k] - g[4 + k]).abs()).fold(0.0, f32::max);
            mean += f64::from(d) / N as f64;
            off += usize::from(!(d < 0.002));
            tilt += usize::from(!(dn < 0.02));
        }
        eprintln!("{:8} mean difference {mean:.5}, colour off at {off} of {N}, normal off at {tilt}", e.name());
        if off > N / 100 || tilt > N / 50 {
            bad.push(e.name());
        }
    }
    assert!(bad.is_empty(), "the shader and the Rust disagree on {bad:?}");
}

fn main() {
    let spv = std::fs::read(std::env::args().nth(1).unwrap()).unwrap(); let a = std::env::args().nth(1).unwrap(); let card = Card::new(&spv, a.ends_with(".wgsl")); eprintln!("start");
    if std::env::args().nth(2).as_deref() == Some("earth") {
        return earth(&card);
    }
    let mut bad = Vec::new();
    for &m in Matter::ALL {
        let at = points(m);
        let mut bytes: Vec<u8> = Vec::with_capacity(N * 80);
        for a in &at {
            let t = m.tint();
            let f = |v: f32| v.to_ne_bytes();
            for v in [a.p, a.n, a.half] {
                v.iter().chain(&[0.0]).for_each(|v| bytes.extend(f(*v)));
            }
            t.iter().for_each(|v| bytes.extend(f(*v)));
            for v in [m.id(), a.seed, a.face as u32] {
                bytes.extend(v.to_ne_bytes());
            }
            for v in [a.px, a.burn, a.wet, a.wear, 0.0, 0.0] {
                bytes.extend(f(v));
            }
        }
        assert_eq!(bytes.len(), N * 96);
        // vec3 albedo, pad, vec3 normal, rough, height, metal -> 48 bytes with the alignment
        let v = card.run(&bytes, (N * 48) as u64);
        let stride = 12;
        let (mut mean, mut off, mut tilt) = (0.0f64, 0usize, 0usize);
        for (a, g) in at.iter().zip(v.chunks_exact(stride)) {
            let c = look(m, a);
            let d = (0..3).map(|k| (c.albedo[k] - g[k]).abs()).fold((c.rough - g[7]).abs().max((c.metal - g[9]).abs()), f32::max);
            let dn = (0..3).map(|k| (c.normal[k] - g[4 + k]).abs()).fold(0.0, f32::max);
            mean += f64::from(d) / N as f64;
            off += usize::from(!(d < 0.002));
            tilt += usize::from(!(dn < 0.02));
        }
        eprintln!("{:13} mean difference {mean:.5}, colour off at {off} of {N}, normal off at {tilt}", m.name());
        if off > N / 100 || tilt > N / 50 {
            bad.push(m.name());
        }
    }
    assert!(bad.is_empty(), "the shader and the Rust disagree on {bad:?}");
}

