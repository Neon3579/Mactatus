//! 성능 카운터(PDH) 쿼리. 카운터는 영어 이름으로 넣는다(PdhAddEnglishCounter라 한국어 Windows에서도 같은 이름).
//! 비율 카운터는 두 번 모아야 값이 나오므로 처음 한 번은 `None`을 돌려준다.

use std::collections::HashMap;

use windows::Win32::System::Performance::{
    PDH_FMT, PDH_FMT_COUNTERVALUE, PDH_FMT_COUNTERVALUE_ITEM_W, PdhGetFormattedCounterValue, PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterArrayW, PdhOpenQueryW,
};
use windows::core::PCWSTR;

use crate::win::{from_wide_ptr, wide};

const PDH_MORE_DATA: u32 = 0x8000_07D2;
/// PDH_FMT_DOUBLE | PDH_FMT_NOCAP100
const FORMAT: PDH_FMT = PDH_FMT(0x0000_0200 | 0x0000_8000);

pub struct Query {
    handle: isize,
    counters: HashMap<&'static str, isize>,
    /// 이름 문자열이 같은 버퍼 안에 들어온다(8바이트 정렬)
    buffer: Vec<u64>,
}

impl Query {
    /// 쿼리를 연다. 카운터를 하나도 못 넣으면(카운터가 꺼진 PC 등) `None`.
    pub fn open(paths: &[&'static str]) -> Option<Query> {
        let mut handle = 0isize;
        if unsafe { PdhOpenQueryW(PCWSTR::null(), 0, &mut handle) } != 0 {
            return None;
        }
        let mut query = Query { handle, counters: HashMap::new(), buffer: Vec::new() };
        for path in paths {
            let text = wide(path);
            let mut counter = 0isize;
            if unsafe { PdhAddEnglishCounterW(handle, PCWSTR(text.as_ptr()), 0, &mut counter) } == 0 {
                query.counters.insert(path, counter);
            } else {
                mactatus_core::log::error("metrics", &format!("성능 카운터를 찾지 못했어요: {path}"));
            }
        }
        (!query.counters.is_empty()).then_some(query)
    }

    pub fn has(&self, path: &str) -> bool {
        self.counters.contains_key(path)
    }

    /// 지금 값을 모은다(비율은 직전에 모은 때와의 차이로 계산된다).
    pub fn collect(&self) -> bool {
        unsafe { PdhCollectQueryData(self.handle) == 0 }
    }

    /// 인스턴스 이름 → 값. 아직 값이 없거나 실패하면 `None`.
    pub fn read(&mut self, path: &str) -> Option<HashMap<String, f64>> {
        let counter = *self.counters.get(path)?;
        for _ in 0..3 {
            let mut size = (self.buffer.len() * 8) as u32;
            let mut count = 0u32;
            let items = (!self.buffer.is_empty()).then(|| self.buffer.as_mut_ptr().cast::<PDH_FMT_COUNTERVALUE_ITEM_W>());
            let status = unsafe { PdhGetFormattedCounterArrayW(counter, FORMAT, &mut size, &mut count, items) };
            if status == PDH_MORE_DATA {
                let wanted = (size as usize).max(self.buffer.len() * 16).max(4096);
                self.buffer = vec![0u64; wanted.div_ceil(8)];
                continue;
            }
            if status != 0 || self.buffer.is_empty() {
                return None;
            }
            let end = self.buffer.as_ptr_range().end.cast::<u16>();
            // SAFETY: PDH가 버퍼 앞쪽에 `count`개 항목을 썼다
            let items = unsafe { std::slice::from_raw_parts(self.buffer.as_ptr().cast::<PDH_FMT_COUNTERVALUE_ITEM_W>(), count as usize) };
            let mut values = HashMap::with_capacity(items.len());
            for item in items {
                // PDH_CSTATUS_VALID_DATA(0) · PDH_CSTATUS_NEW_DATA(1)만 쓴다
                if item.FmtValue.CStatus > 1 {
                    continue;
                }
                let name = item.szName.0.cast_const();
                let limit = if name.is_null() || name >= end { 0 } else { (unsafe { end.offset_from(name) }) as usize };
                let Some(name) = (unsafe { from_wide_ptr(name, limit) }) else { continue };
                values.insert(name, unsafe { item.FmtValue.Anonymous.doubleValue });
            }
            return Some(values);
        }
        None
    }

    /// 인스턴스가 하나뿐인 카운터(예: _Total)의 값.
    pub fn read_single(&mut self, path: &str) -> Option<f64> {
        let counter = *self.counters.get(path)?;
        let mut value = PDH_FMT_COUNTERVALUE::default();
        let status = unsafe { PdhGetFormattedCounterValue(counter, FORMAT, None, &mut value) };
        if status != 0 || value.CStatus > 1 { return None; }
        Some(unsafe { value.Anonymous.doubleValue })
    }
}

impl Drop for Query {
    fn drop(&mut self) {
        unsafe {
            PdhCloseQuery(self.handle);
        }
    }
}
