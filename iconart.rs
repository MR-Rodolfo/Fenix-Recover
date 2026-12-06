#![allow(dead_code)]
// Icono vectorial de Fenix Recover: escudo, archivo y flecha de recuperación.
pub fn render(size: u32) -> Vec<u8> {
    let mut out = vec![0u8; (size * size * 4) as usize];
    const SS: u32 = 3;
    let n = (SS * SS) as f32;
    for py in 0..size {
        for px in 0..size {
            let (mut rr, mut gg, mut bb, mut aa) = (0.0, 0.0, 0.0, 0.0);
            for sy in 0..SS {
                for sx in 0..SS {
                    let x = (px as f32 + (sx as f32 + 0.5) / SS as f32) / size as f32;
                    let y = (py as f32 + (sy as f32 + 0.5) / SS as f32) / size as f32;
                    if !rounded(x, y) { continue; }
                    let t = (x + y) * 0.5;
                    let mut c = (36.0 + 24.0*t, 83.0 + 34.0*t, 170.0 + 48.0*t);
                    if shield(x,y) { c = (245.0, 248.0, 255.0); }
                    if file_shape(x,y) { c = (47.0, 92.0, 185.0); }
                    if file_lines(x,y) { c = (255.0, 255.0, 255.0); }
                    if recovery_arrow(x,y) { c = (30.0, 190.0, 145.0); }
                    rr += c.0; gg += c.1; bb += c.2; aa += 1.0;
                }
            }
            let i = ((py * size + px) * 4) as usize;
            if aa > 0.0 {
                out[i] = (rr/aa) as u8; out[i+1] = (gg/aa) as u8;
                out[i+2] = (bb/aa) as u8; out[i+3] = (255.0*aa/n) as u8;
            }
        }
    }
    out
}
fn rounded(x:f32,y:f32)->bool {
    let r=0.19; let h=0.48;
    let dx=((x-0.5).abs()-(h-r)).max(0.0);
    let dy=((y-0.5).abs()-(h-r)).max(0.0);
    dx*dx+dy*dy <= r*r
}
fn shield(x:f32,y:f32)->bool {
    // Silueta de escudo centrada, con punta inferior.
    let inside = x>0.19 && x<0.81 && y>0.17 && y<0.76
        && (y < 0.53 || (x-0.5).abs() < (0.81-y)*0.95);
    let lower = y>=0.53 && y<0.86 && (x-0.5).abs() < (0.86-y)*0.95;
    inside || lower
}
fn file_shape(x:f32,y:f32)->bool {
    x>0.36 && x<0.66 && y>0.30 && y<0.68
        && !(x>0.56 && y<0.40 && x-y>0.17)
}
fn file_lines(x:f32,y:f32)->bool {
    file_shape(x,y) && ((y>0.43 && y<0.46 && x<0.59) ||
      (y>0.51 && y<0.54 && x<0.59) || (y>0.59 && y<0.62 && x<0.54))
}
fn recovery_arrow(x:f32,y:f32)->bool {
    // Flecha curva simplificada en la parte baja derecha.
    let dx=x-0.62; let dy=y-0.61;
    let d=(dx*dx+dy*dy).sqrt();
    let arc=(d-0.17).abs()<0.035 && x>0.48 && y>0.48;
    let head = (x>0.69 && x<0.82 && y>0.53 && y<0.67)
        && ((x-0.75).abs()+(y-0.60).abs()*0.8<0.13);
    arc || head
}
pub fn make_ico(sizes: &[u32]) -> Vec<u8> {
    let mut images=Vec::new();
    for &s in sizes {
        let rgba=render(s); let mut d=Vec::new();
        d.extend(40u32.to_le_bytes()); d.extend((s as i32).to_le_bytes());
        d.extend(((s*2) as i32).to_le_bytes()); d.extend(1u16.to_le_bytes());
        d.extend(32u16.to_le_bytes()); d.extend(0u32.to_le_bytes());
        d.extend(0u32.to_le_bytes()); d.extend([0u8;16]);
        for y in (0..s).rev() { for x in 0..s {
            let i=((y*s+x)*4) as usize;
            d.extend([rgba[i+2],rgba[i+1],rgba[i],rgba[i+3]]);
        }}
        let mask_row=(s+31)/32*4;
        d.extend(std::iter::repeat(0u8).take((mask_row*s) as usize));
        images.push(d);
    }
    let mut ico=Vec::new(); ico.extend(0u16.to_le_bytes());
    ico.extend(1u16.to_le_bytes()); ico.extend((sizes.len() as u16).to_le_bytes());
    let mut offset=6+16*sizes.len() as u32;
    for (i,&s) in sizes.iter().enumerate() {
        ico.push(if s>=256 {0} else {s as u8}); ico.push(if s>=256 {0} else {s as u8});
        ico.extend([0,0]); ico.extend(1u16.to_le_bytes()); ico.extend(32u16.to_le_bytes());
        ico.extend((images[i].len() as u32).to_le_bytes()); ico.extend(offset.to_le_bytes());
        offset += images[i].len() as u32;
    }
    for img in images { ico.extend(img); }
    ico
}
