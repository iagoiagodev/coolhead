//! Abre as bibliotecas que vêm com os drivers.

use windows::Win32::Foundation::HMODULE;
use windows::Win32::System::LibraryLoader::{
    GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
};
use windows::core::{HSTRING, PCSTR};

#[derive(Clone, Copy)]
pub struct Library(HMODULE);

impl Library {
    /// Só da pasta do Windows, para onde os drivers a copiam: uma cópia largada em outra pasta não
    /// entra. Fica aberta até o app fechar.
    pub fn open(name: &str) -> Option<Self> {
        // SAFETY: o nome é um texto válido.
        let module =
            unsafe { LoadLibraryExW(&HSTRING::from(name), None, LOAD_LIBRARY_SEARCH_SYSTEM32) };
        module.ok().map(Self)
    }

    /// # Safety
    /// `F` precisa ser o tipo exato da função.
    pub unsafe fn get<F: Copy>(self, name: &std::ffi::CStr) -> Option<F> {
        const { assert!(size_of::<F>() == size_of::<usize>()) };
        // SAFETY: a biblioteca está aberta e o nome termina em zero.
        let address = unsafe { GetProcAddress(self.0, PCSTR(name.as_ptr().cast())) }?;
        // SAFETY: ponteiros de função têm o mesmo tamanho, e quem chama garante o tipo.
        Some(unsafe { std::mem::transmute_copy(&address) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_library_or_function_is_none() {
        assert!(Library::open("nao-existe-mesmo.dll").is_none());
        let kernel = Library::open("kernel32.dll").unwrap();
        type Tick = unsafe extern "system" fn() -> u64;
        // SAFETY: é o tipo oficial de GetTickCount64.
        unsafe {
            assert!(kernel.get::<Tick>(c"GetTickCount64").is_some());
            assert!(kernel.get::<Tick>(c"NaoExiste").is_none());
        }
    }
}
