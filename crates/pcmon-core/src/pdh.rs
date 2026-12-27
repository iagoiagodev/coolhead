//! Contadores de desempenho do Windows (os mesmos do Gerenciador de Tarefas).
//! Usa os nomes em inglês para funcionar em qualquer idioma do Windows.

use std::collections::BTreeMap;

use anyhow::{Result, bail};
use windows::Win32::System::Performance::{
    PDH_CSTATUS_NEW_DATA, PDH_CSTATUS_VALID_DATA, PDH_FMT, PDH_FMT_COUNTERVALUE_ITEM_W,
    PDH_FMT_DOUBLE, PDH_HCOUNTER, PDH_HQUERY, PDH_MORE_DATA, PdhAddEnglishCounterW, PdhCloseQuery,
    PdhCollectQueryData, PdhGetFormattedCounterArrayW, PdhOpenQueryW,
};
use windows::core::{HSTRING, PCWSTR};

/// Permite valores acima de 100% (o turbo passa do clock base).
const PDH_FMT_NOCAP100: u32 = 0x8000;

pub struct Query(PDH_HQUERY);

// SAFETY: o handle não é ligado a uma thread, e `Query` tem um só dono.
unsafe impl Send for Query {}

#[derive(Clone, Copy)]
pub struct Counter(PDH_HCOUNTER);

// SAFETY: só é usado junto da `Query` que o criou.
unsafe impl Send for Counter {}

impl Query {
    pub fn new() -> Result<Self> {
        let mut query = PDH_HQUERY::default();
        // SAFETY: `query` é um ponteiro de saída válido.
        let status = unsafe { PdhOpenQueryW(PCWSTR::null(), 0, &mut query) };
        if status != 0 {
            bail!("PdhOpenQuery falhou: 0x{status:08X}");
        }
        Ok(Self(query))
    }

    /// `None` quando o contador não existe neste PC.
    pub fn add(&self, path: &str) -> Option<Counter> {
        let mut counter = PDH_HCOUNTER::default();
        // SAFETY: a consulta está aberta e `counter` é um ponteiro de saída válido.
        let status =
            unsafe { PdhAddEnglishCounterW(self.0, &HSTRING::from(path), 0, &mut counter) };
        (status == 0).then_some(Counter(counter))
    }

    pub fn collect(&self) -> Result<()> {
        // SAFETY: a consulta está aberta.
        let status = unsafe { PdhCollectQueryData(self.0) };
        if status != 0 {
            bail!("PdhCollectQueryData falhou: 0x{status:08X}");
        }
        Ok(())
    }

    /// Valor de cada instância. Vazio quando não há leitura.
    pub fn values(&self, counter: Option<Counter>) -> BTreeMap<String, f64> {
        let Some(Counter(counter)) = counter else {
            return BTreeMap::new();
        };
        let format = PDH_FMT(PDH_FMT_DOUBLE.0 | PDH_FMT_NOCAP100);
        let (mut bytes, mut count) = (0u32, 0u32);
        // SAFETY: sem buffer, a chamada só informa o tamanho necessário.
        let status =
            unsafe { PdhGetFormattedCounterArrayW(counter, format, &mut bytes, &mut count, None) };
        if status != PDH_MORE_DATA {
            return BTreeMap::new();
        }

        // O PDH guarda os textos depois dos itens, no mesmo buffer.
        let item_size = size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>();
        let mut buffer: Vec<PDH_FMT_COUNTERVALUE_ITEM_W> =
            Vec::with_capacity((bytes as usize).div_ceil(item_size));
        // SAFETY: o buffer é alinhado e tem pelo menos `bytes` bytes.
        let status = unsafe {
            PdhGetFormattedCounterArrayW(
                counter,
                format,
                &mut bytes,
                &mut count,
                Some(buffer.as_mut_ptr()),
            )
        };
        if status != 0 {
            return BTreeMap::new();
        }
        // SAFETY: em caso de sucesso, o PDH preencheu `count` itens.
        unsafe { buffer.set_len(count as usize) };

        buffer
            .iter()
            .filter(|item| {
                let status = item.FmtValue.CStatus;
                status == PDH_CSTATUS_VALID_DATA || status == PDH_CSTATUS_NEW_DATA
            })
            .filter_map(|item| {
                // SAFETY: `szName` aponta para dentro de `buffer`, e o formato pedido foi double.
                let (name, value) = unsafe {
                    (
                        item.szName.to_string().ok()?,
                        item.FmtValue.Anonymous.doubleValue,
                    )
                };
                value.is_finite().then_some((name, value))
            })
            .collect()
    }
}

impl Drop for Query {
    fn drop(&mut self) {
        // SAFETY: a consulta foi aberta em `new` e é fechada uma única vez.
        unsafe { PdhCloseQuery(self.0) };
    }
}
