#[path = "iconart.rs"]
mod iconart;

use std::{env, fs, path::PathBuf, process::Command};

const MANIFEST: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3">
    <security><requestedPrivileges>
      <requestedExecutionLevel level="requireAdministrator" uiAccess="false"/>
    </requestedPrivileges></security>
  </trustInfo>
</assembly>
"#;

fn le16(v: &mut Vec<u8>, x: u16) { v.extend_from_slice(&x.to_le_bytes()); }
fn le32(v: &mut Vec<u8>, x: u32) { v.extend_from_slice(&x.to_le_bytes()); }

fn resource(res: &mut Vec<u8>, kind: u16, id: u16, data: &[u8]) {
    le32(res, data.len() as u32); le32(res, 32);
    le16(res, 0xFFFF); le16(res, kind); le16(res, 0xFFFF); le16(res, id);
    le32(res, 0); le16(res, 0x0030); le16(res, 0x0409);
    le32(res, 0); le32(res, 0);
    res.extend_from_slice(data);
    while res.len()%4 != 0 { res.push(0); }
}
fn build_res(ico: &[u8]) -> Vec<u8> {
    let mut res=vec![0,0,0,0,32,0,0,0,0xFF,0xFF,0,0,0xFF,0xFF,0,0];
    res.extend_from_slice(&[0;16]);
    let count=u16::from_le_bytes([ico[4],ico[5]]) as usize;
    let mut group=Vec::new(); le16(&mut group,0); le16(&mut group,1); le16(&mut group,count as u16);
    for i in 0..count {
        let e=&ico[6+i*16..6+(i+1)*16];
        let size=u32::from_le_bytes([e[8],e[9],e[10],e[11]]) as usize;
        let off=u32::from_le_bytes([e[12],e[13],e[14],e[15]]) as usize;
        let id=(i+1) as u16;
        resource(&mut res,3,id,&ico[off..off+size]);
        group.extend_from_slice(&e[..12]); le16(&mut group,id);
    }
    resource(&mut res,14,1,&group);
    resource(&mut res,24,1,MANIFEST.as_bytes());
    res
}
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=iconart.rs");
    if env::var("CARGO_CFG_TARGET_OS").as_deref()!=Ok("windows") { return; }
    let out=PathBuf::from(env::var("OUT_DIR").unwrap());
    let ico=iconart::make_ico(&[16,24,32,48,64,128,256]);
    let ico_path=out.join("fenix-recover.ico");
    fs::write(&ico_path,&ico).unwrap();
    let res=build_res(&ico);
    match env::var("CARGO_CFG_TARGET_ENV").as_deref() {
        Ok("msvc") => {
            let path=out.join("fenix-recover.res");
            fs::write(&path,res).unwrap();
            println!("cargo:rustc-link-arg-bins={}",path.display());
        }
        Ok("gnu") => {
            let rc=out.join("fenix-recover.rc");
            let obj=out.join("fenix-recover.o");
            let rc_text=format!("1 ICON \"{}\"\n1 24 \"{}\"\n",
                ico_path.display().to_string().replace('\\',"\\\\"),
                write_manifest(&out));
            fs::write(&rc,rc_text).unwrap();
            let status=Command::new("windres").arg(&rc).arg("-O").arg("coff").arg("-o").arg(&obj).status()
                .expect("No se encontró windres. Instala mingw-w64-ucrt-x86_64-binutils.");
            assert!(status.success(),"windres no pudo generar los recursos del icono.");
            println!("cargo:rustc-link-arg-bins={}",obj.display());
        }
        _ => println!("cargo:warning=El icono incrustado solo está configurado para Windows MSVC/GNU."),
    }
}
fn write_manifest(out: &PathBuf) -> String {
    let p=out.join("fenix-recover.manifest");
    fs::write(&p,MANIFEST).unwrap();
    p.display().to_string().replace('\\',"\\\\")
}
