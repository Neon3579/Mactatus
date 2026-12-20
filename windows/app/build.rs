//! 실행 파일에 넣을 Windows 리소스(앱 매니페스트·버전 정보)를 COFF 오브젝트 파일로 직접 만들어 링커에 넘긴다.
//! gnu 도구 모음에는 리소스 컴파일러(rc·windres)가 없어서 외부 도구·크레이트 없이 만든다.
//! 버전 정보의 파일 설명("Mactatus")은 알림 머리글과 작업 관리자에 보이는 이름이다.

use std::collections::BTreeMap;
use std::path::PathBuf;

const RT_VERSION: u16 = 16;
const RT_MANIFEST: u16 = 24;
/// 언어 중립(C#판 실행 파일과 같음)
const LANGUAGE_NEUTRAL: u16 = 0;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=mactatus.manifest");
    let target = |name: &str| std::env::var(name).unwrap_or_default();
    if target("CARGO_CFG_TARGET_OS") != "windows" || target("CARGO_CFG_TARGET_ENV") != "gnu" || target("CARGO_CFG_TARGET_ARCH") != "x86_64" {
        println!("cargo:warning=리소스(매니페스트·버전 정보)는 x86_64-pc-windows-gnu에서만 넣는다");
        return;
    }
    let manifest = std::fs::read("mactatus.manifest").expect("mactatus.manifest를 읽지 못함");
    let version = std::env::var("CARGO_PKG_VERSION").expect("CARGO_PKG_VERSION");
    let resources = [(RT_VERSION, 1, LANGUAGE_NEUTRAL, version_info(&version)), (RT_MANIFEST, 1, LANGUAGE_NEUTRAL, manifest)];
    let path = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR")).join("resources.o");
    std::fs::write(&path, coff(&resources)).expect("resources.o를 쓰지 못함");
    // 오브젝트 파일은 참조가 없어도 통째로 링크된다(.rsrc는 링커 스크립트가 KEEP으로 남긴다)
    println!("cargo:rustc-link-arg-bins={}", path.display());
}

// 버전 정보(VS_VERSIONINFO)

fn version_info(version: &str) -> Vec<u8> {
    let parts: Vec<u16> = version.split('.').map(|part| part.parse().unwrap_or(0)).chain(std::iter::repeat(0)).take(4).collect();
    let most = (u32::from(parts[0]) << 16) | u32::from(parts[1]);
    let least = (u32::from(parts[2]) << 16) | u32::from(parts[3]);
    let dotted = format!("{}.{}.{}.{}", parts[0], parts[1], parts[2], parts[3]);

    // VS_FIXEDFILEINFO: 서명 · 구조 버전 · 파일 버전 · 제품 버전 · 플래그 마스크 · 플래그 · OS(NT Win32) · 종류(앱) · 하위 종류 · 날짜
    let mut fixed = Vec::new();
    for value in [0xFEEF_04BD_u32, 0x0001_0000, most, least, most, least, 0x3F, 0, 0x0004_0004, 1, 0, 0, 0] {
        fixed.extend_from_slice(&value.to_le_bytes());
    }
    let strings: Vec<Vec<u8>> = [
        ("FileDescription", "Mactatus"),
        ("FileVersion", dotted.as_str()),
        ("InternalName", "mactatus"),
        ("OriginalFilename", "mactatus.exe"),
        ("ProductName", "Mactatus"),
        ("ProductVersion", version),
    ]
    .iter()
    .map(|(key, value)| {
        let text = utf16z(value);
        // 값 길이는 글자 수(끝의 0 포함)
        block(key, &text, (text.len() / 2) as u16, 1, &[])
    })
    .collect();
    // 언어 중립(0000) · 유니코드(04b0)
    let table = block("000004b0", &[], 0, 1, &strings);
    let string_info = block("StringFileInfo", &[], 0, 1, &[table]);
    let translation = block("Translation", &[0x00, 0x00, 0xB0, 0x04], 4, 0, &[]);
    let var_info = block("VarFileInfo", &[], 0, 1, &[translation]);
    block("VS_VERSION_INFO", &fixed, fixed.len() as u16, 0, &[string_info, var_info])
}

/// 버전 정보의 블록 하나: 길이 · 값 길이 · 종류(0 이진, 1 글자) · 이름(UTF-16) · 값 · 자식들. 각 부분은 4바이트에 맞춘다.
fn block(key: &str, value: &[u8], value_length: u16, kind: u16, children: &[Vec<u8>]) -> Vec<u8> {
    let mut bytes = vec![0, 0];
    bytes.extend_from_slice(&value_length.to_le_bytes());
    bytes.extend_from_slice(&kind.to_le_bytes());
    bytes.extend_from_slice(&utf16z(key));
    align(&mut bytes, 4);
    bytes.extend_from_slice(value);
    for child in children {
        align(&mut bytes, 4);
        bytes.extend_from_slice(child);
    }
    let length = u16::try_from(bytes.len()).expect("버전 정보가 너무 큼");
    bytes[..2].copy_from_slice(&length.to_le_bytes());
    bytes
}

fn utf16z(text: &str) -> Vec<u8> {
    text.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect()
}

fn align(bytes: &mut Vec<u8>, to: usize) {
    bytes.resize(bytes.len().next_multiple_of(to), 0);
}

// 리소스 섹션(.rsrc)과 COFF 오브젝트

/// 종류 → 번호 → 언어의 세 단계 디렉터리, 데이터 항목, 데이터 순서로 놓는다.
/// 데이터 항목의 주소(RVA)는 링커가 채우도록 재배치(IMAGE_REL_AMD64_ADDR32NB)를 단다.
fn coff(resources: &[(u16, u16, u16, Vec<u8>)]) -> Vec<u8> {
    let mut tree: BTreeMap<u16, BTreeMap<u16, BTreeMap<u16, &[u8]>>> = BTreeMap::new();
    for (kind, id, language, data) in resources {
        tree.entry(*kind).or_default().entry(*id).or_default().insert(*language, data);
    }
    let directory_size = |entries: usize| 16 + 8 * entries;

    // 자리 잡기
    let mut offset = directory_size(tree.len());
    let mut id_directories = Vec::new();
    for ids in tree.values() {
        id_directories.push(offset);
        offset += directory_size(ids.len());
    }
    let mut language_directories = Vec::new();
    for languages in tree.values().flat_map(BTreeMap::values) {
        language_directories.push(offset);
        offset += directory_size(languages.len());
    }
    let data: Vec<&[u8]> = tree.values().flat_map(BTreeMap::values).flat_map(BTreeMap::values).copied().collect();
    let entries: Vec<usize> = (0..data.len()).map(|index| offset + 16 * index).collect();
    offset += 16 * data.len();
    let mut blobs = Vec::new();
    for blob in &data {
        offset = offset.next_multiple_of(8);
        blobs.push(offset);
        offset += blob.len();
    }

    // 쓰기
    let mut section = vec![0u8; offset.next_multiple_of(8)];
    let subdirectory = |offset: usize| offset as u32 | 0x8000_0000;
    write_directory(&mut section, 0, tree.keys().zip(&id_directories).map(|(kind, at)| (u32::from(*kind), subdirectory(*at))));
    let mut language_index = 0;
    let mut entry_index = 0;
    for (ids, at) in tree.values().zip(&id_directories) {
        let mut children = Vec::new();
        for (id, languages) in ids {
            children.push((u32::from(*id), subdirectory(language_directories[language_index])));
            let mut targets = Vec::new();
            for language in languages.keys() {
                targets.push((u32::from(*language), entries[entry_index] as u32));
                entry_index += 1;
            }
            write_directory(&mut section, language_directories[language_index], targets.into_iter());
            language_index += 1;
        }
        write_directory(&mut section, *at, children.into_iter());
    }
    for ((entry, blob), bytes) in entries.iter().zip(&blobs).zip(&data) {
        // IMAGE_RESOURCE_DATA_ENTRY: 주소(섹션 안 위치, 링커가 RVA로 바꿈) · 크기 · 코드 페이지 · 예약
        put_u32(&mut section, *entry, *blob as u32);
        put_u32(&mut section, entry + 4, bytes.len() as u32);
        section[*blob..*blob + bytes.len()].copy_from_slice(bytes);
    }

    let header_size = 20 + 40;
    let relocations_at = header_size + section.len();
    let symbols_at = relocations_at + 10 * entries.len();
    let mut file = Vec::with_capacity(symbols_at + 22);
    // IMAGE_FILE_HEADER: x86-64 · 섹션 1개 · 시각 0 · 기호 표 위치 · 기호 1개 · 선택 헤더 없음 · 특성 없음
    file.extend_from_slice(&0x8664_u16.to_le_bytes());
    file.extend_from_slice(&1u16.to_le_bytes());
    file.extend_from_slice(&0u32.to_le_bytes());
    file.extend_from_slice(&(symbols_at as u32).to_le_bytes());
    file.extend_from_slice(&1u32.to_le_bytes());
    file.extend_from_slice(&0u16.to_le_bytes());
    file.extend_from_slice(&0u16.to_le_bytes());
    // IMAGE_SECTION_HEADER
    file.extend_from_slice(b".rsrc\0\0\0");
    file.extend_from_slice(&0u32.to_le_bytes());
    file.extend_from_slice(&0u32.to_le_bytes());
    file.extend_from_slice(&(section.len() as u32).to_le_bytes());
    file.extend_from_slice(&(header_size as u32).to_le_bytes());
    file.extend_from_slice(&(relocations_at as u32).to_le_bytes());
    file.extend_from_slice(&0u32.to_le_bytes());
    file.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    file.extend_from_slice(&0u16.to_le_bytes());
    // 초기화된 데이터 · 8바이트 맞춤 · 읽기
    file.extend_from_slice(&0x4040_0040_u32.to_le_bytes());
    file.extend_from_slice(&section);
    // 재배치: 데이터 항목의 주소 → 섹션 기호(0번) 기준 RVA
    for entry in &entries {
        file.extend_from_slice(&(*entry as u32).to_le_bytes());
        file.extend_from_slice(&0u32.to_le_bytes());
        file.extend_from_slice(&3u16.to_le_bytes());
    }
    // 기호 하나(.rsrc 섹션, static)와 빈 문자열 표
    file.extend_from_slice(b".rsrc\0\0\0");
    file.extend_from_slice(&0u32.to_le_bytes());
    file.extend_from_slice(&1i16.to_le_bytes());
    file.extend_from_slice(&0u16.to_le_bytes());
    file.push(3);
    file.push(0);
    file.extend_from_slice(&4u32.to_le_bytes());
    file
}

/// IMAGE_RESOURCE_DIRECTORY(이름 없이 번호 항목만, 번호 순서)와 그 항목들.
fn write_directory(section: &mut [u8], at: usize, entries: impl Iterator<Item = (u32, u32)>) {
    let mut count = 0u16;
    for (index, (id, target)) in entries.enumerate() {
        put_u32(section, at + 16 + 8 * index, id);
        put_u32(section, at + 20 + 8 * index, target);
        count += 1;
    }
    section[at + 14..at + 16].copy_from_slice(&count.to_le_bytes());
}

fn put_u32(bytes: &mut [u8], at: usize, value: u32) {
    bytes[at..at + 4].copy_from_slice(&value.to_le_bytes());
}
