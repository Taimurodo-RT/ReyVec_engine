// Небо сцены (Кр.2): формула Preetham, свет неба на поверхность по 9 гармоникам и переход
// к белому ACES. Перевод строка в строку из crates/reyvec-sdf/src/sky.rs (процессор —
// эталон, тесты там). Запись неба — по адресу в слове SCENE_SKY заголовка сцены
// (space.slang), раскладка — Sky::words. Подключать после space.slang.

// Слова записи (как Sky::words).
static const uint SKY_SUN_LIGHT = 3;
static const uint SKY_GROUND = 6;
static const uint SKY_SCALE = 9;
static const uint SKY_ZENITH = 10;
static const uint SKY_PEREZ = 13;
static const uint SKY_THETA_S = 28;
static const uint SKY_SH = 29;

bool sky_on()
{
    return pc.scene[SCENE_SKY] != 0;
}

float sky_float(uint k)
{
    return asfloat(pc.scene[pc.scene[SCENE_SKY] + k]);
}

float3 sky_float3(uint k)
{
    return float3(sky_float(k), sky_float(k + 1), sky_float(k + 2));
}

// Как sky::perez: `c` — начало пяти коэффициентов в записи.
float sky_perez(uint c, float cos_theta, float gamma)
{
    float cg = cos(gamma);
    return (1.0 + sky_float(c) * exp(sky_float(c + 1) / max(cos_theta, 0.01)))
        * (1.0 + sky_float(c + 2) * exp(sky_float(c + 3) * gamma) + sky_float(c + 4) * cg * cg);
}

// Как sky::xyy_to_rgb.
float3 sky_xyy_rgb(float x, float y, float big_y)
{
    y = max(y, 1e-4);
    float xx = x / y * big_y;
    float zz = (1.0 - x - y) / y * big_y;
    return max(float3(3.2406 * xx - 1.5372 * big_y - 0.4986 * zz,
                      -0.9689 * xx + 1.8758 * big_y + 0.0415 * zz,
                      0.0557 * xx - 0.2040 * big_y + 1.0570 * zz),
               float3(0.0, 0.0, 0.0));
}

// Как Sky::sky_above.
float3 sky_above(float3 dir)
{
    float cos_theta = max(dir.y, 0.0);
    float3 sun = SUN;
    float3 sun_up = normalize(float3(sun.x, max(sun.y, 0.0), sun.z));
    float gamma = acos(clamp(dot(dir, sun_up), -1.0, 1.0));
    float theta_s = sky_float(SKY_THETA_S);
    float fy = sky_perez(SKY_PEREZ, cos_theta, gamma) / sky_perez(SKY_PEREZ, 1.0, theta_s);
    float fx = sky_perez(SKY_PEREZ + 5, cos_theta, gamma) / sky_perez(SKY_PEREZ + 5, 1.0, theta_s);
    float fyc = sky_perez(SKY_PEREZ + 10, cos_theta, gamma) / sky_perez(SKY_PEREZ + 10, 1.0, theta_s);
    float3 z = sky_float3(SKY_ZENITH);
    return sky_xyy_rgb(z.y * fx, z.z * fyc, z.x * fy) * sky_float(SKY_SCALE);
}

// Яркость неба в направлении `dir` без солнечного диска; под горизонтом — земля. Как
// Sky::radiance.
float3 sky_radiance(float3 dir)
{
    if (dir.y < 0.0)
    {
        float2 flat_dir = dir.xz;
        float len = length(flat_dir);
        float3 h = len > 1e-6 ? float3(flat_dir.x / len, 0.0, flat_dir.y / len) : float3(1.0, 0.0, 0.0);
        float k = saturate(-dir.y * 8.0);
        return lerp(sky_above(h), sky_float3(SKY_GROUND), k);
    }
    return sky_above(dir);
}

// Солнечный диск и ореол вокруг него (только для неба за сценой, не для дымки).
float3 sky_sun_disk(float3 dir)
{
    float c = dot(dir, SUN);
    float disk = saturate((c - 0.99996) / (0.99999 - 0.99996));
    float3 light = sky_float3(SKY_SUN_LIGHT);
    return light * (30.0 * disk + 0.15 * pow(saturate(c), 600.0));
}

// Как sky::sh_basis.
void sky_sh_basis(float3 d, out float b[9])
{
    b[0] = 0.282095;
    b[1] = 0.488603 * d.y;
    b[2] = 0.488603 * d.z;
    b[3] = 0.488603 * d.x;
    b[4] = 1.092548 * d.x * d.y;
    b[5] = 1.092548 * d.y * d.z;
    b[6] = 0.315392 * (3.0 * d.z * d.z - 1.0);
    b[7] = 1.092548 * d.x * d.z;
    b[8] = 0.546274 * (d.x * d.x - d.y * d.y);
}

// Свет неба и земли на поверхность с нормалью `n`. Как Sky::ambient.
float3 sky_ambient(float3 n)
{
    float b[9];
    sky_sh_basis(n, b);
    float3 s = float3(0.0, 0.0, 0.0);
    for (uint k = 0; k < 9; k++)
        s += sky_float3(SKY_SH + 3 * k) * b[k];
    return max(s, float3(0.0, 0.0, 0.0));
}

// Переход к белому ACES (Narkowicz 2015). Как sky::aces.
float3 sky_aces(float3 x)
{
    float3 a = x * (x * 2.51 + 0.03);
    float3 b = x * (x * 2.43 + 0.59) + 0.14;
    return saturate(a / b);
}

// Итог пикселя: у сцены с небом — переход к белому ACES (свет в ней в единицах движка,
// ярче 1), без неба — как есть.
float3 sky_finish(float3 c)
{
    return sky_on() ? sky_aces(c) : c;
}
