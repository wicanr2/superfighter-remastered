#!/usr/bin/env python3
"""Rust 版本機推廣片（規格 057）。在 sf-rust-promo 映像內執行，由 promo.sh 掛載：
/project 唯讀（儲存庫）、/work（workplace/rust-remake）、/orig 唯讀（原版 125 檔）、/out（dist-all/<版號>/promo）。

子命令：
  script   產生輸入腳本（標題 → 雙打 → P1 金太極、P2 小丑；對戰由 promo_render --bot 操作）
  marks    第一輪：不開 HD、不輸出畫面，量各同步點的虛擬時刻與雙方生命、位置
  render   第二輪：開 HD 算繪整段畫面與對戰期間的原貌／HD 並排，演奏整段聲音；核對兩輪遊戲狀態相同
  compose  依第二輪時刻剪輯，加報紙版面與說明文字，合成成片
  check    成片檢查、抽樣圖與收據
"""
import array
import hashlib
import json
import os
import subprocess
import sys
import wave
from pathlib import Path

VERSION = Path('/project/rust-remake/VERSION').read_text().strip()
WORK = Path('/work/promo') / VERSION
BIN = Path('/work/target/release/examples/promo_render')
FONT = Path('/work/soundfont/FluidR3_GM.sf2')
HD = Path('/project/assets/hd')
ORIG = Path('/orig')
OUT = Path('/out')
FINAL = OUT / f'{VERSION}-local-promo.mp4'

TITLE, SELECT, BATTLE = 0x102D5, 0x1110B, 0x15D9F
RIGHT, ENTER = 0x4D, 0x1C
# 選角：P1 金太極（7），P2 小丑（9）。游標從 0 起，右鍵加一；P2 的游標從 P1 選的格開始。
FIGHTERS = (7, 9)
STOP = '13963:1:10'
FPS = 60
RATE = 48_000
SPF = RATE // FPS  # 每格的聲音取樣數

# 報紙版面（取材自遊戲的結果報紙）：米白紙、墨黑字、紅標題。
PAPER, INK, RED, DIM = '#EDE4CF', '#1E1B16', '#B0221A', '#5A5247'
BOLD, REGULAR = 'Noto-Serif-CJK-TC-Bold', 'Noto-Serif-CJK-TC'
NOTE = ['畫面與聲音以正式程式', '依虛擬時鐘逐格算出']


def sha(path):
    h = hashlib.sha256()
    with open(path, 'rb') as f:
        for block in iter(lambda: f.read(1 << 20), b''):
            h.update(block)
    return h.hexdigest()


def run(cmd, timeout=1800, log=None):
    cmd = list(map(str, cmd))
    print('$', ' '.join(cmd), flush=True)
    if log is None:
        subprocess.run(cmd, check=True, timeout=timeout)
        return
    with open(log, 'w') as f:
        r = subprocess.run(cmd, stdout=f, stderr=subprocess.STDOUT, timeout=timeout)
    print(Path(log).read_text()[-3000:])
    if r.returncode:
        sys.exit(f'失敗（{r.returncode}）：{cmd[0]}')


def out_of(cmd):
    return subprocess.run(list(map(str, cmd)), check=True, capture_output=True, text=True).stdout


# ---------------------------------------------------------------- 輸入與算繪

class Script:
    def __init__(self):
        self.lines = []

    def key(self, site, n, down, code):
        self.lines.append((site, n, 'down' if down else 'up', code))

    def tap(self, site, n, code, hold=2):
        self.key(site, n, True, code)
        self.key(site, n + hold, False, code)

    def text(self, notes):
        out = ['sf-promo-input/1'] + [f'# {n}' for n in notes]
        out += [f'{s:X} {n} {a} {c:02X}' for s, n, a, c in self.lines]
        return '\n'.join(out) + '\n'


def build_script():
    s = Script()
    notes = ['規格 057 推廣片：標題 → 雙打 → P1 金太極、P2 小丑；對戰按鍵由 promo_render --bot 依雙方位置決定。',
             '同步點計數注入（同 sf-desktop tests/hd.rs）；102D5 標題選單、1110B 選角、15D9F 對戰格。']
    # 標題停留後按右到雙打、Enter 進選角。選角每步隔 8 輪（約 0.86 秒），讓畫面看得清楚。
    s.tap(TITLE, 120, RIGHT)
    s.key(TITLE, 150, True, ENTER)
    s.key(SELECT, 1, False, ENTER)
    n = 14
    for _ in range(FIGHTERS[0]):
        s.tap(SELECT, n, RIGHT)
        n += 8
    s.tap(SELECT, n + 4, ENTER)
    n += 18
    for _ in range((FIGHTERS[1] + 11 - FIGHTERS[0]) % 11):
        s.tap(SELECT, n, RIGHT)
        n += 8
    # 選角在 P2 按下 Enter 後結束；放開在對戰第 1 格送（對戰中 Enter 是 P2 的拳）。
    s.key(SELECT, n + 6, True, ENTER)
    s.key(BATTLE, 1, False, ENTER)
    return s.text(notes)


def cmd_script():
    WORK.mkdir(parents=True, exist_ok=True)
    (WORK / 'input.txt').write_text(build_script())
    print(WORK / 'input.txt')


def show(marks):
    print(json.dumps({k: v for k, v in marks.items() if k not in ('sites', 'health')}, ensure_ascii=False, indent=1))
    for s, n, t, v in marks['health']:
        print(f'{s} #{n:5d} {t / 1e6:7.2f}s 生命 {v[0]:3d}/{v[1]:3d}  X {v[2]:4d}/{v[3]:4d}  路徑 {v[4]:02X}/{v[5]:02X}')
    for site, m in marks['sites'].items():
        e = ', '.join(f'{n}@{t / 1e6:.2f}' for n, t in m['entries'][:12])
        print(f'{site}: count {m["count"]} {m["first_us"] / 1e6:.2f}–{m["last_us"] / 1e6:.2f} s; {e}')


def cmd_marks(stop):
    cmd_script()
    out = WORK / 'pass1'
    out.mkdir(parents=True, exist_ok=True)
    run([BIN, ORIG, WORK / 'input.txt', out, '--bot', '--stop', stop, '--limit', '400'], log=out / 'run.log')
    show(json.loads((out / 'marks.json').read_text()))


def cmd_render():
    cmd_script()
    first = json.loads((WORK / 'pass1' / 'marks.json').read_text())
    battle = first['sites']['15D9F']['first_us']
    announce = first['sites']['13963']['first_us']
    segments = [
        dict(name='full', start_us=0, end_us=announce + 10_000_000, layout='hd'),
        dict(name='split', start_us=battle, end_us=announce, layout='split'),
    ]
    out = WORK / 'pass2'
    out.mkdir(parents=True, exist_ok=True)
    (out / 'segments.json').write_text(json.dumps(segments, indent=1) + '\n')
    run([BIN, ORIG, WORK / 'input.txt', out, '--bot', '--stop', STOP, '--limit', '400',
         '--hd', HD, '--soundfont', FONT, '--segments', out / 'segments.json'], timeout=3000, log=out / 'run.log')
    second = json.loads((out / 'marks.json').read_text())
    # 第二輪開 HD；遊戲時刻、生命、位置與動作路徑都要與第一輪相同，表示 HD 沒有改到遊戲。
    if first['sites'] != second['sites'] or first['health'] != second['health']:
        sys.exit('兩輪的遊戲狀態不同')
    print(json.dumps({k: v for k, v in second.items() if k not in ('sites', 'health')}, ensure_ascii=False, indent=1))


# ---------------------------------------------------------------- 版面

def text_width(font, size, text):
    return int(out_of(['convert', '-font', font, '-pointsize', size, f'label:{text}', '-format', '%w', 'info:']))


class Page:
    """以 ImageMagick 畫一張 1280×720 的紙面；記下每段文字的外框，超出可用寬度就拒絕。"""

    def __init__(self):
        self.ops = []
        self.boxes = []

    def rect(self, x0, y0, x1, y1, colour=INK):
        self.ops += ['-fill', colour, '-draw', f'rectangle {x0},{y0} {x1},{y1}']

    def text(self, x, y, s, size, font=REGULAR, colour=INK, limit=None, centre_in=None):
        w = text_width(font, size, s)
        if centre_in is not None:
            x = centre_in[0] + (centre_in[1] - centre_in[0] - w) // 2
            limit = centre_in[1] - x
        if limit is not None and w > limit:
            sys.exit(f'文字超出 {limit} px（{w} px）：{s}')
        self.ops += ['-font', font, '-pointsize', str(size), '-fill', colour, '-annotate', f'+{x}+{y}', s]
        self.boxes.append(dict(text=s, x=x, y=y, w=w, size=size))

    def save(self, path):
        run(['convert', '-size', '1280x720', f'xc:{PAPER}', '-attenuate', '0.12', '+noise', 'Uniform',
             '-blur', '0x0.6', '-gravity', 'NorthWest', *self.ops, path])
        return self.boxes


def column(headline, body, head_colour=INK, head_size=46, masthead=('快打至尊', f'Rust 重寫版　{VERSION}')):
    """左側 960×720 放遊戲畫面，右側 320 寬的報紙欄。"""
    p = Page()
    x, lim = 984, 272
    p.rect(960, 0, 962, 720)
    p.text(x, 22, masthead[0], 30, BOLD, RED, lim)
    p.text(x, 64, masthead[1], 15, REGULAR, DIM, lim)
    p.rect(x, 92, 1256, 95)
    p.rect(x, 99, 1256, 100)
    y = 118
    for line in headline:
        p.text(x, y, line, head_size, BOLD, head_colour, lim)
        y += head_size + 16
    y += 14
    for line in body:
        if line:
            p.text(x, y, line, 24, REGULAR, INK, lim)
        y += 38
    if y > 620:
        sys.exit(f'欄位文字太長：{headline}')
    p.rect(x, 640, 1256, 641)
    for i, line in enumerate(NOTE):
        p.text(x, 652 + i * 24, line, 16, REGULAR, DIM, lim)
    return p


def split_page():
    """上下為報紙標題與說明，中間 1280×480 是左原貌、右 HD。"""
    p = Page()
    p.text(24, 14, '快打至尊', 30, BOLD, RED, 400)
    p.text(200, 26, f'Rust 重寫版　{VERSION}', 15, REGULAR, DIM, 400)
    p.text(24, 56, '原貌與 HD，同一格畫面', 44, BOLD, INK, 1232)
    p.rect(0, 116, 1280, 119)
    p.rect(0, 601, 1280, 604)
    p.rect(639, 604, 641, 676)
    p.text(0, 616, '原貌：320×200 最近鄰放大', 26, BOLD, INK, centre_in=(0, 640))
    p.text(0, 650, '遊戲寫進畫面記憶體的點陣', 18, REGULAR, DIM, centre_in=(0, 640))
    p.text(0, 616, 'HD：同一狀態合成', 26, BOLD, INK, centre_in=(640, 1280))
    p.text(0, 650, '背景、角色、光效、影子與介面換成手繪素材', 18, REGULAR, DIM, centre_in=(640, 1280))
    p.text(0, 688, 'F12 隨時切換，不改變遊戲狀態　｜　' + ''.join(NOTE), 16, REGULAR, DIM, centre_in=(0, 1280))
    return p


def end_page():
    p = Page()
    p.text(0, 20, '快打至尊', 64, BOLD, RED, centre_in=(0, 1280))
    p.text(0, 112, f'Rust 重寫版　{VERSION}', 22, REGULAR, DIM, centre_in=(0, 1280))
    p.rect(60, 150, 1220, 153)
    p.rect(60, 157, 1220, 158)
    p.rect(58, 188, 702, 672)  # 靜止畫格的外框，畫格疊在 (60,190)
    x, lim = 740, 480
    p.text(x, 190, '三平台原生桌面版', 40, BOLD, INK, lim)
    lines = ['Windows・macOS・Linux', '', '原版遊戲邏輯以 Rust 重寫', '30 份 trace 與原版逐格對拍', '',
             'HD 呈現、原曲 MIDI', '手把與四格快捷招', '', '原版資料需玩家自備']
    y = 262
    for line in lines:
        if line:
            p.text(x, y, line, 26, REGULAR, INK, lim)
        y += 42
    p.rect(x, 640, 1220, 641)
    p.text(x, 652, ''.join(NOTE), 16, REGULAR, DIM, lim)
    return p


# ---------------------------------------------------------------- 剪輯

def plan(marks):
    """各段：（名稱, 來源, 起始格, 格數, 版面）。起始格以整段畫面的 60 fps 格號表示，聲音取同一時刻。"""
    s = marks['sites']
    t = lambda us: round(us * FPS / 1_000_000)
    title, select_first, select_last = s['102D5']['first_us'], s['1110B']['first_us'], s['1110B']['last_us']
    opening, announce = s['15CFD']['first_us'], s['13963']['first_us']
    sec = FPS
    return [
        ('title', 'full', t(title) - 20, 8 * sec, 'column'),
        ('select', 'full', t(select_first) + 53, t(select_last) - 18 - (t(select_first) + 53), 'column'),
        ('fight', 'full', t(opening) - 3, 18 * sec, 'column'),
        ('split', 'split', t(announce) - 25 * sec, 10 * sec, 'split'),
        ('ko', 'full', t(announce) - 2 - 11 * sec, 11 * sec, 'column'),
        ('end', 'card', t(title) - 20 + 8 * sec, 7 * sec, 'card'),
    ]


TEXT = {
    'title': dict(headline=['快打至尊'], head_colour=RED, head_size=64, masthead=('SUPER FIGHTER', VERSION),
                  body=['Rust 重寫版', '', 'DOS 原版 SF.EXE', '的遊戲邏輯', '以 Rust 重寫', '',
                        '30 份 trace', '與原版逐格對拍']),
    'select': dict(headline=['雙打選角'], body=['十一名角色', '三名魔王在第二排', '', '1P　金太極', '2P　小丑', '',
                                            '選角畫面與肖像', '換成 HD 素材']),
    'fight': dict(headline=['對戰'], body=['規則與判定照原版', '', 'HD 背景、角色、', '光效、影子與介面', '',
                                       '雙方由測試程式', '依位置送一般按鍵', '與快捷招']),
    'ko': dict(headline=['KO'], head_size=64, body=['金太極擊倒小丑', '拿下第一回合', '', '倒地與勝利姿態', '換成 HD 素材']),
}


def wav_slice(src, first_frame, frames, fade_in=0.01, fade_out=0.01):
    """取整段聲音中第 first_frame 格起 frames 格的取樣（每格 800 個），兩端淡入淡出。"""
    with wave.open(str(src)) as w:
        assert (w.getframerate(), w.getnchannels(), w.getsampwidth()) == (RATE, 2, 2)
        w.setpos(first_frame * SPF)
        data = array.array('h', w.readframes(frames * SPF))
    n = frames * SPF
    if len(data) != 2 * n:
        sys.exit(f'聲音不足：要 {n} 取樣，只有 {len(data) // 2}')
    fi, fo = int(fade_in * RATE), int(fade_out * RATE)
    for i in range(fi):
        g = i / fi
        data[2 * i] = int(data[2 * i] * g)
        data[2 * i + 1] = int(data[2 * i + 1] * g)
    for i in range(fo):
        g = i / fo
        j = n - 1 - i
        data[2 * j] = int(data[2 * j] * g)
        data[2 * j + 1] = int(data[2 * j + 1] * g)
    return data


def encode(args, out):
    run(['ffmpeg', '-hide_banner', '-loglevel', 'error', '-y', *args, '-an', '-c:v', 'libx264', '-preset', 'medium',
         '-crf', '16', '-pix_fmt', 'yuv420p', '-r', str(FPS), '-threads', '3', out], timeout=1800)


def cmd_compose():
    src = WORK / 'pass2'
    marks = json.loads((src / 'marks.json').read_text())
    split_start = next(s for s in marks['segments'] if s['name'] == 'split')['start_us']
    build = WORK / 'compose'
    build.mkdir(parents=True, exist_ok=True)
    pieces, audio, receipt = [], array.array('h'), []
    for name, source, first, frames, layout in plan(marks):
        bg = build / f'{name}.png'
        if layout == 'column':
            boxes = column(**TEXT[name]).save(bg)
        elif layout == 'split':
            boxes = split_page().save(bg)
        else:
            # 結尾：KO 前一刻的 HD 畫格做靜止圖，聲音接標題曲。
            still = build / 'end-still.png'
            ko_first = next(p for p in plan(marks) if p[0] == 'ko')
            at = (ko_first[2] + ko_first[3] - 90) / FPS
            run(['ffmpeg', '-hide_banner', '-loglevel', 'error', '-y', '-ss', f'{at:.4f}', '-i', src / 'seg-full.mp4',
                 '-frames:v', '1', '-vf', 'scale=640:480:flags=lanczos', still])
            boxes = end_page().save(bg)
            run(['convert', bg, still, '-geometry', '+60+190', '-composite', bg])
        piece = build / f'{name}.mp4'
        dur = frames / FPS
        if layout == 'card':
            encode(['-loop', '1', '-framerate', str(FPS), '-i', bg, '-frames:v', str(frames),
                    '-vf', f'fade=t=in:st=0:d=0.4,fade=t=out:st={dur - 1.2:.3f}:d=1.2:c=black'], piece)
            audio.extend(wav_slice(src / 'audio.wav', first, frames, fade_in=0.6, fade_out=2.5))
            receipt.append(dict(name=name, layout=layout, frames=frames, audio_from_frame=first, boxes=boxes))
            pieces.append(piece)
            continue
        if source == 'full':
            k0 = first
        else:
            # 並排一段的第 k 格時刻是 start + k/60 秒；換成同一時刻。
            k0 = round(first - split_start * FPS / 1_000_000)
        k1 = k0 + frames - 1
        scale = 'scale=960:720:flags=lanczos,' if layout == 'column' else ''
        pos = '0:0' if layout == 'column' else '0:120'
        encode(['-loop', '1', '-framerate', str(FPS), '-i', bg, '-i', src / f'seg-{source}.mp4', '-filter_complex',
                f"[1:v]select='between(n\\,{k0}\\,{k1})',setpts=N/{FPS}/TB,{scale}setsar=1[g];"
                f'[0:v][g]overlay={pos}:eof_action=endall,format=yuv420p', '-frames:v', str(frames)], piece)
        audio.extend(wav_slice(src / 'audio.wav', first, frames))
        receipt.append(dict(name=name, layout=layout, source=f'seg-{source}.mp4', source_first_frame=k0,
                            frames=frames, virtual_start_s=first / FPS, virtual_end_s=(first + frames) / FPS, boxes=boxes))
        pieces.append(piece)
    with wave.open(str(build / 'audio.wav'), 'wb') as w:
        w.setnchannels(2)
        w.setsampwidth(2)
        w.setframerate(RATE)
        w.writeframes(audio.tobytes())
    (build / 'list.txt').write_text(''.join(f"file '{p}'\n" for p in pieces))
    OUT.mkdir(parents=True, exist_ok=True)
    run(['ffmpeg', '-hide_banner', '-loglevel', 'error', '-y', '-f', 'concat', '-safe', '0', '-i', build / 'list.txt',
         '-i', build / 'audio.wav', '-map', '0:v', '-map', '1:a', '-c:v', 'copy', '-c:a', 'aac', '-b:a', '192k',
         '-movflags', '+faststart', FINAL])
    (build / 'timeline.json').write_text(json.dumps(receipt, ensure_ascii=False, indent=1) + '\n')
    print(FINAL, sum(r['frames'] for r in receipt) / FPS, '秒')


# ---------------------------------------------------------------- 檢查

def probe(path):
    return json.loads(out_of(['ffprobe', '-v', 'error', '-show_entries',
                              'format=duration,size:stream=codec_type,codec_name,width,height,r_frame_rate,nb_frames,sample_rate,channels',
                              '-of', 'json', path]))


def volume(path, start, dur):
    r = subprocess.run(['ffmpeg', '-hide_banner', '-ss', f'{start:.3f}', '-t', f'{dur:.3f}', '-i', str(path), '-vn',
                        '-af', 'volumedetect', '-f', 'null', '-'], capture_output=True, text=True, check=True)
    v = {}
    for line in r.stderr.splitlines():
        for key in ('mean_volume', 'max_volume'):
            if key in line:
                v[key] = float(line.split(':')[1].split()[0])
    return v


def detect(path, flt, key):
    r = subprocess.run(['ffmpeg', '-hide_banner', '-i', str(path), '-vf', flt, '-an', '-f', 'null', '-'],
                       capture_output=True, text=True, check=True)
    return [line.split(']', 1)[1].strip() for line in r.stderr.splitlines() if key in line]


def cmd_check():
    build = WORK / 'compose'
    timeline = json.loads((build / 'timeline.json').read_text())
    marks = json.loads((WORK / 'pass2' / 'marks.json').read_text())
    info = probe(FINAL)
    v = next(s for s in info['streams'] if s['codec_type'] == 'video')
    a = next(s for s in info['streams'] if s['codec_type'] == 'audio')
    frames = sum(t['frames'] for t in timeline)
    problems = []
    if (v['codec_name'], v['width'], v['height'], v['r_frame_rate']) != ('h264', 1280, 720, '60/1'):
        problems.append(f'視訊格式 {v}')
    if int(v['nb_frames']) != frames:
        problems.append(f'格數 {v["nb_frames"]}，應為 {frames}')
    if (a['codec_name'], a['sample_rate'], a['channels']) != ('aac', '48000', 2):
        problems.append(f'音訊格式 {a}')
    dec = subprocess.run(['ffmpeg', '-hide_banner', '-v', 'error', '-i', str(FINAL), '-f', 'null', '-'],
                         capture_output=True, text=True)
    if dec.returncode or dec.stderr.strip():
        problems.append(f'解碼錯誤：{dec.stderr.strip()[:500]}')
    segs, t = [], 0.0
    for seg in timeline:
        dur = seg['frames'] / FPS
        vol = volume(FINAL, t, dur)
        segs.append(dict(name=seg['name'], start_s=round(t, 3), duration_s=round(dur, 3), **vol))
        if vol.get('mean_volume', -99) < -45:
            problems.append(f'{seg["name"]} 近乎無聲：{vol}')
        if vol.get('max_volume', 0) > -1.0:
            problems.append(f'{seg["name"]} 峰值過高：{vol}')
        t += dur
    black = detect(FINAL, 'blackdetect=d=0.5:pix_th=0.10', 'black_start')
    # 結尾卡的最後 1.2 秒淡出到黑，屬於設計；其餘不應有黑段。
    end_start = sum(x['frames'] for x in timeline[:-1]) / FPS
    black_bad = [b for b in black if float(b.split('black_start:')[1].split()[0]) < end_start + timeline[-1]['frames'] / FPS - 1.3]
    if black_bad:
        problems.append(f'黑段：{black_bad}')
    freeze = detect(FINAL, 'freezedetect=n=0.003:d=2', 'freeze_start')
    # 3×3 抽樣圖：各段中點，結尾卡另取。
    sheet = OUT / f'{VERSION}-promo-contact.png'
    cuts, t = [], 0.0
    for seg in timeline:
        dur = seg['frames'] / FPS
        cuts += [t + dur * 0.5] if seg['name'] in ('title', 'end', 'split') else [t + dur * 0.3, t + dur * 0.75]
        t += dur
    cuts = cuts[:9]
    tmp = WORK / 'compose' / 'sheet'
    tmp.mkdir(exist_ok=True)
    for i, c in enumerate(cuts):
        run(['ffmpeg', '-hide_banner', '-loglevel', 'error', '-y', '-ss', f'{c:.3f}', '-i', FINAL, '-frames:v', '1',
             '-vf', 'scale=640:360', tmp / f'{i}.png'])
    rows = [['(', *[tmp / f'{i}.png' for i in range(r * 3, min(r * 3 + 3, len(cuts)))], '+append', ')'] for r in range(3)]
    run(['convert', *[x for r in rows for x in r], '-append', sheet])
    checks = dict(
        version=VERSION, file=FINAL.name, sha256=sha(FINAL), bytes=FINAL.stat().st_size,
        video=v, audio=a, frames=frames, duration_s=frames / FPS, segments=segs,
        blackdetect=black, freezedetect_over_2s=freeze, contact_sheet=dict(file=sheet.name, sha256=sha(sheet),
                                                                            at_s=[round(c, 2) for c in cuts]),
        renderer=dict(recomposed=marks['recomposed'], recompose_failed=marks['recompose_failed'],
                      original_files=marks['original_files'], presents=marks['presents'],
                      segments=marks['segments'], audio_peak=marks['audio_peak']),
        problems=problems,
        not_verified=['人耳抽聽與完整人工觀看由使用者簽收', '離線算繪不代表實機的畫面速度或音訊延遲'],
    )
    (OUT / 'promo-checks.json').write_text(json.dumps(checks, ensure_ascii=False, indent=1) + '\n')
    tools = dict(ffmpeg=out_of(['ffmpeg', '-version']).splitlines()[0],
                 imagemagick=out_of(['convert', '-version']).splitlines()[0])
    source = dict(
        version=VERSION, spec='docs/spec/057-rust-promo.md',
        git_head=os.environ.get('PROMO_GIT_HEAD'), git_dirty_paths=int(os.environ.get('PROMO_GIT_DIRTY', '-1')),
        renderer=dict(path='rust-remake/crates/sf-desktop/examples/promo_render.rs', binary_sha256=sha(BIN)),
        tools=tools,
        inputs={str(p.relative_to(WORK)): sha(p) for p in [WORK / 'input.txt', WORK / 'pass2' / 'segments.json',
                                                            WORK / 'pass2' / 'marks.json', WORK / 'pass2' / 'audio.wav',
                                                            WORK / 'pass2' / 'seg-full.mp4', WORK / 'pass2' / 'seg-split.mp4']},
        hd_catalog_sha256=sha(HD / 'catalog.json'), soundfont=dict(file=FONT.name, sha256=sha(FONT)),
        original=dict(files=marks['original_files'], checked_by='sf_desktop::original::check'),
        timeline=timeline,
        method='虛擬時鐘離線算繪：sf-desktop 的 Desktop host、HD 合成與 Mixer；輸入為普通按鍵（標題與選角照腳本，對戰由 --bot 依雙方位置決定）',
    )
    (OUT / 'source.json').write_text(json.dumps(source, ensure_ascii=False, indent=1) + '\n')
    print(json.dumps(dict(sha256=checks['sha256'], duration_s=checks['duration_s'], segments=segs, black=black,
                          freeze=freeze, problems=problems), ensure_ascii=False, indent=1))
    if problems:
        sys.exit('檢查未通過')


def main():
    if len(sys.argv) < 2:
        sys.exit(__doc__)
    c = sys.argv[1]
    if c == 'script':
        cmd_script()
    elif c == 'marks':
        cmd_marks(sys.argv[2] if len(sys.argv) > 2 else STOP)
    elif c == 'render':
        cmd_render()
    elif c == 'compose':
        cmd_compose()
    elif c == 'check':
        cmd_check()
    else:
        sys.exit(f'不認得的子命令：{c}')


if __name__ == '__main__':
    main()
