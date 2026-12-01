//! Байты сохранения воды: способ, размер сетки и числа, повторы сжаты.
//!
//! Устройство: `RVW1`, байт способа, два размера (`u32`), потом пары «сколько раз
//! (`u32`), число (`f32`, точно по битам)». Вода в покое — длинные одинаковые полосы
//! (пусто, полные клетки, ровный уровень), поэтому сжимается в разы.

pub(crate) const STILL: u8 = 1;
pub(crate) const CELLS: u8 = 2;
pub(crate) const PIPES: u8 = 3;

const MAGIC: &[u8; 4] = b"RVW1";

pub(crate) fn write(kind: u8, size: &[usize; 2], values: &[f32]) -> Vec<u8> {
    let mut out = Vec::with_capacity(16 + values.len() / 4);
    out.extend_from_slice(MAGIC);
    out.push(kind);
    out.extend_from_slice(&(size[0] as u32).to_le_bytes());
    out.extend_from_slice(&(size[1] as u32).to_le_bytes());
    let mut k = 0;
    while k < values.len() {
        let bits = values[k].to_bits();
        let mut run = 1;
        while k + run < values.len() && values[k + run].to_bits() == bits {
            run += 1;
        }
        out.extend_from_slice(&(run as u32).to_le_bytes());
        out.extend_from_slice(&bits.to_le_bytes());
        k += run;
    }
    out
}

pub(crate) fn read(bytes: &[u8], kind: u8, size: [usize; 2]) -> Result<Vec<f32>, String> {
    if bytes.len() < 13 || &bytes[..4] != MAGIC {
        return Err("сохранение воды: это не байты воды".into());
    }
    if bytes[4] != kind {
        return Err(format!(
            "сохранение воды: другой способ ({} вместо {kind})",
            bytes[4]
        ));
    }
    let u =
        |at: usize| u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]);
    let saved = [u(5) as usize, u(9) as usize];
    if saved != size {
        return Err(format!(
            "сохранение воды: сетка {} × {}, а у водоёма {} × {}",
            saved[0], saved[1], size[0], size[1]
        ));
    }
    let total = size[0] * size[1];
    let mut values = Vec::with_capacity(total);
    let mut at = 13;
    while at + 8 <= bytes.len() {
        let run = u(at) as usize;
        let v = f32::from_bits(u(at + 4));
        if run == 0 || values.len() + run > total {
            return Err("сохранение воды: испорченные байты".into());
        }
        values.resize(values.len() + run, v);
        at += 8;
    }
    if at != bytes.len() || values.len() != total {
        return Err("сохранение воды: байты обрезаны".into());
    }
    Ok(values)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runs_pack_and_unpack() {
        let mut v = vec![0.0f32; 1000];
        v[10] = 0.5;
        v[11] = 0.5;
        v.extend(std::iter::repeat_n(1.0, 1000));
        let b = write(CELLS, &[100, 20], &v);
        assert!(b.len() < 60, "{}", b.len());
        assert_eq!(read(&b, CELLS, [100, 20]).expect("байты"), v);
        assert!(read(&b, PIPES, [100, 20]).is_err());
        assert!(read(&b, CELLS, [20, 100]).is_err());
        assert!(read(&b[..b.len() - 1], CELLS, [100, 20]).is_err());
    }
}
