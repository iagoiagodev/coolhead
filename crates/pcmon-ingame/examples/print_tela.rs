//! Print da tela que funciona em tela cheia exclusiva: `print_tela <arquivo.bmp>`.
//!
//! O print comum do Windows devolve ali a última imagem de antes da exclusiva.

use windows::Win32::Foundation::HMODULE;
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::core::{Interface, Result};

fn main() -> Result<()> {
    let file = std::env::args().nth(1).expect("arquivo");
    for attempt in 1..=20 {
        match capture() {
            Ok(image) => {
                std::fs::write(&file, image).expect("salvar o print");
                println!("salvo na tentativa {attempt}");
                return Ok(());
            }
            Err(error) => println!("tentativa {attempt}: {error}"),
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    std::process::exit(1);
}

fn capture() -> Result<Vec<u8>> {
    // SAFETY: tudo nesta thread; as linhas lidas ficam dentro da cópia mapeada.
    unsafe {
        let (mut device, mut context) = (None, None);
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_FLAG(0),
            None,
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            Some(&mut context),
        )?;
        let (device, context) = (device.unwrap(), context.unwrap());
        let output: IDXGIOutput1 = device
            .cast::<IDXGIDevice>()?
            .GetAdapter()?
            .EnumOutputs(0)?
            .cast()?;
        let duplication = output.DuplicateOutput(&device)?;
        let mut info = DXGI_OUTDUPL_FRAME_INFO::default();
        let mut resource = None;
        loop {
            duplication.AcquireNextFrame(1000, &mut info, &mut resource)?;
            // Zero quer dizer que só o mouse mudou e a imagem ainda não veio.
            if info.LastPresentTime != 0 {
                break;
            }
            resource = None;
            duplication.ReleaseFrame()?;
        }
        let screen: ID3D11Texture2D = resource.unwrap().cast()?;
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        screen.GetDesc(&mut desc);
        desc.Usage = D3D11_USAGE_STAGING;
        desc.BindFlags = 0;
        desc.MiscFlags = 0;
        desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
        let mut copy = None;
        device.CreateTexture2D(&desc, None, Some(&mut copy))?;
        let copy = copy.unwrap();
        context.CopyResource(&copy, &screen);
        let mut data = D3D11_MAPPED_SUBRESOURCE::default();
        context.Map(&copy, 0, D3D11_MAP_READ, 0, Some(&mut data))?;
        println!("{}x{} formato {}", desc.Width, desc.Height, desc.Format.0);
        // BMP de 32 bits, com a primeira linha em cima.
        let size = desc.Width * desc.Height * 4;
        let mut file = b"BM".to_vec();
        let height = -(desc.Height as i32);
        for value in [54 + size, 0, 54, 40, desc.Width, height as u32] {
            file.extend(value.to_le_bytes());
        }
        file.extend([1, 0, 32, 0]);
        file.extend([0; 24]);
        for y in 0..desc.Height as usize {
            let row = data.pData.cast::<u8>().add(y * data.RowPitch as usize);
            file.extend(std::slice::from_raw_parts(row, desc.Width as usize * 4));
        }
        context.Unmap(&copy, 0);
        Ok(file)
    }
}
