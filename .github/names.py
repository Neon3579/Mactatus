# 임시: macOS에 들어 있는 번역 파일에서 정식 이름을 찾는다. names.py <결과 파일>
import json, os, plistlib, re, sys

WANT = """메뉴 막대
메뉴 막대에서 허용
메뉴 막대에서 보지 않음
메뉴 막대에서 보기
메뉴 막대에서 항상 보기
메뉴 막대 제어기
손쉬운 사용
시스템 설정
로그인 항목
로그인 항목 및 확장 프로그램
로그인 시 열기
활성 상태 보기
저전력 모드
훑어보기
휴지통으로 이동
휴지통
마크업
Finder에서 보기
Finder에서 가리기
앱 메모리
와이어드 메모리
압축됨
압축
캐시된 파일
사용된 스왑 공간
스왑 사용
메모리 압력
최대 용량
전원 어댑터
입력 소스
날씨
블루투스
알림
허용
허용 안 함
붙여넣기
고정
고정 해제
스크린샷
다운로드
클립보드
제어 센터
효율
성능
효율성 코어
성능 코어
충전 중
전원 연결됨
재생 중인 항목 없음
재생 중이 아님
지금 재생 중
이전 트랙
다음 트랙
일시 정지
재생
종료
주기 수
사이클 수
연결됨
연결 끊김
연결 해제됨
연결 안 됨
왼쪽
오른쪽
케이스
음량
볼륨
켬
끔
읽은 데이터
쓴 데이터
사용자
시스템
디스크
네트워크
배터리
다시 시작
나중에
언어
언어 및 지역
개인정보 보호 및 보안
다른 앱에서 붙여넣기
데스크탑
데스크탑 폴더
다운로드 폴더
클립보드로 복사
붙여넣기 허용
복사
열기
검색
설정…
권한
기본 음량
도움말
버전
모두 지우기
제거
공유
이미지
내장 디스플레이
노치""".split('\n')
want = {re.sub(r'\s+', ' ', w) for w in WANT}
# 문장 속에 들어 있는 것도 몇 개 본다
PARTS = ['메뉴 막대에서 허용', '메뉴 막대에서 보지', '와이어드', '메모리 압력', '최대 용량', '저전력 모드', '붙여넣기를 허용', '손쉬운 사용 권한', '로그인할 때', '로그인 시']
LANGS = {'en': ('en', 'en_US', 'English', 'Base'), 'ja': ('ja', 'Japanese'), 'zh': ('zh_CN', 'zh-Hans', 'zh_Hans')}

def flat(table, prefix=''):
    for key, value in table.items():
        if isinstance(value, dict):
            yield from flat(value, prefix + key + '/')
        elif isinstance(value, str):
            yield prefix + key, value

def pick(tables, names):
    for name in names:
        if name in tables:
            return dict(flat(tables[name]))
    return {}

rows, count = {}, 0
def look(path, tables):
    global count
    count += 1
    ko = pick(tables, ('ko', 'Korean'))
    if not ko:
        return
    others = {lang: pick(tables, names) for lang, names in LANGS.items()}
    for key, value in ko.items():
        text = re.sub(r'\s+', ' ', value.replace('\u200b', '').replace('\u200e', '')).strip()
        if text in want or any(p in text for p in PARTS):
            found = tuple(others[lang].get(key, '') for lang in ('en', 'ja', 'zh'))
            entry = rows.setdefault(text, {}).setdefault(found, [0, []])
            entry[0] += 1
            if len(entry[1]) < 4:
                entry[1].append(path.split('/Contents/')[0].rsplit('/', 1)[-1] + ' ' + os.path.basename(path) + ' ' + key[:60])

ROOTS = ['/System/Library', '/System/Applications', '/System/iOSSupport', '/usr/share', '/Applications']
for root in ROOTS:
    for folder, dirs, files in os.walk(root):
        if folder.startswith('/Applications/Xcode'):
            dirs[:] = []
            continue
        if folder.endswith('.lproj') and os.path.basename(folder) in ('ko.lproj', 'Korean.lproj'):
            base = os.path.dirname(folder)
            for f in files:
                if f.endswith(('.strings', '.stringsdict')):
                    tables = {}
                    for name in ('ko', 'Korean') + sum(LANGS.values(), ()):
                        p = os.path.join(base, name + '.lproj', f)
                        if os.path.exists(p):
                            try:
                                tables[name] = plistlib.load(open(p, 'rb'))
                            except Exception:
                                pass
                    if tables:
                        look(os.path.join(base, f), tables)
        for f in files:
            if f.endswith('.loctable'):
                p = os.path.join(folder, f)
                try:
                    look(p, plistlib.load(open(p, 'rb')))
                except Exception as error:
                    print('읽지 못함', p, error)
with open(sys.argv[1], 'w', encoding='utf-8') as out:
    out.write(f'파일 {count}개\n')
    for text in WANT + sorted(set(rows) - want):
        out.write(f'\n## {text}\n')
        for found, (n, where) in sorted(rows.get(text, {}).items(), key=lambda item: -item[1][0])[:12]:
            out.write(f'{n}회 | ' + ' | '.join(x.replace('\n', '⏎') for x in found) + ' | ' + ' ; '.join(where) + '\n')
print('끝', count, len(rows))
