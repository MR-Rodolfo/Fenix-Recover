// Mete el icono y el permiso de administrador DENTRO del .exe, sin .rc ni herramientas externas:
// escribe el archivo de recursos de Windows (.res) y se lo pasa al enlazador de MSVC.
// El icono se lee de assets/icon.ico solo al compilar: el .exe final ya lo lleva dentro.
use std::{env, fs, path::PathBuf};

const ICO: &[u8] = include_bytes!("assets/icon.ico");

const MANIFEST: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3">
    <security>
      <requestedPrivileges>
        <requestedExecutionLevel level="requireAdministrator" uiAccess="false"/>
      </requestedPrivileges>
    </security>
  </trustInfo>
</assembly>
"#;

fn le16(v: &mut Vec<u8>, x: u16) {
    v.extend_from_slice(&x.to_le_bytes());
}

fn le32(v: &mut Vec<u8>, x: u32) {
    v.extend_from_slice(&x.to_le_bytes());
}

/// Agrega un recurso con tipo e id numéricos al formato binario .res.
fn resource(res: &mut Vec<u8>, kind: u16, id: u16, data: &[u8]) {
    le32(res, data.len() as u32); // tamaño de los datos
    le32(res, 32); // tamaño de esta cabecera
    le16(res, 0xFFFF);
    le16(res, kind); // tipo
    le16(res, 0xFFFF);
    le16(res, id); // nombre (id)
    le32(res, 0); // versión de datos
    le16(res, 0x0030); // banderas de memoria
    le16(res, 0x0409); // idioma
    le32(res, 0); // versión
    le32(res, 0); // características
    res.extend_from_slice(data);
    while res.len() % 4 != 0 {
        res.push(0);
    }
}

fn build_res() -> Vec<u8> {
    // Todo archivo .res empieza con un recurso vacío.
    let mut res = vec![0, 0, 0, 0, 32, 0, 0, 0, 0xFF, 0xFF, 0, 0, 0xFF, 0xFF, 0, 0];
    res.extend_from_slice(&[0; 16]);

    // Cada imagen del .ico es un recurso RT_ICON; el grupo RT_GROUP_ICON las enlaza.
    let count = u16::from_le_bytes([ICO[4], ICO[5]]) as usize;
    let mut group = Vec::new();
    le16(&mut group, 0);
    le16(&mut group, 1);
    le16(&mut group, count as u16);
    for i in 0..count {
        let e = &ICO[6 + i * 16..6 + (i + 1) * 16];
        let size = u32::from_le_bytes([e[8], e[9], e[10], e[11]]) as usize;
        let offset = u32::from_le_bytes([e[12], e[13], e[14], e[15]]) as usize;
        let id = (i + 1) as u16;
        resource(&mut res, 3, id, &ICO[offset..offset + size]);
        group.extend_from_slice(&e[..12]);
        le16(&mut group, id);
    }
    resource(&mut res, 14, 1, &group);
    resource(&mut res, 24, 1, MANIFEST.as_bytes());
    res
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/icon.ico");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    if env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("msvc") {
        println!("cargo:warning=El icono del .exe solo se incrusta con el compilador MSVC (el de la ventana si sale).");
        return;
    }
    let path = PathBuf::from(env::var("OUT_DIR").unwrap()).join("fenix-recover.res");
    fs::write(&path, build_res()).unwrap();
    println!("cargo:rustc-link-arg-bins={}", path.display());
}
