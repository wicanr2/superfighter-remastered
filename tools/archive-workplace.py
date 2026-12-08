"""封存歷史研究中介檔；保留可驗證、可逐檔還原的標準 tar.gz。"""
import argparse
import datetime
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import stat
import subprocess
import tarfile
import tempfile
import time
from urllib.parse import unquote

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument('action', choices=['plan', 'create', 'verify', 'prune', 'restore'])
parser.add_argument('--root', type=Path, default=Path(__file__).resolve().parents[1])
parser.add_argument('--destination', type=Path)
parser.add_argument('--path', action='append', default=[])
args = parser.parse_args()
assert Path('/.dockerenv').exists(), '請在 Docker 內執行'
assert os.getuid() == 1000, '請使用 UID/GID 1000:1000'
root = args.root.resolve()
work = root/'workplace'
index = work/'maintenance-evidence-20261026.json'
archive = work/'maintenance-evidence-20261026.tar.gz'

def retention_prefixes():
    if (root/'civ1go').is_dir() and (root/'matching').is_dir():
        return ['workplace/orig/', 'workplace/analysis/', 'workplace/matching/', 'workplace/fonts/']
    return ['workplace/orig/', 'workplace/dosgolem-source/', 'workplace/cache/', 'workplace/bin/', 'workplace/release-v1-runtime/', 'workplace/flow-study-v1/runtime/', 'workplace/flow-study-v1/source/', 'workplace/flow-study-v1/v103-bin/', 'workplace/flow-study-v1/virtualgl_3.1.4_amd64.deb']

def sha(path):
    with path.open('rb') as f:
        return hashlib.file_digest(f, 'sha256').hexdigest()

def signature(path):
    s = path.lstat()
    assert stat.S_ISREG(s.st_mode) and s.st_uid == s.st_gid == 1000, str(path)
    return [s.st_ino, s.st_size, s.st_mtime_ns, stat.S_IMODE(s.st_mode)]

def write_index(data):
    assert work.stat().st_uid == work.stat().st_gid == 1000
    temp = index.with_suffix('.json.tmp')
    with temp.open('x') as f:
        json.dump(data, f, ensure_ascii=False, indent=2)
        f.write('\n')
    os.replace(temp, index)

def verify(data):
    assert sha(archive) == data['archive_sha256']
    seen, regular, checked = set(), {}, 0
    with tarfile.open(archive, 'r|gz') as tf:
        for member in tf:
            assert member.name in data['files'] and member.name not in seen
            row = data['files'][member.name]
            if member.islnk():
                assert member.linkname == row['stored_as']
                assert regular[member.linkname] == row['sha256']
            else:
                assert member.isfile() and member.size == row['signature'][1]
                with tf.extractfile(member) as f:
                    value = hashlib.file_digest(f, 'sha256').hexdigest()
                assert value == row['sha256'], member.name
                regular[member.name] = value
            assert member.mode == row['signature'][3]
            assert member.uid == member.gid == 1000
            seen.add(member.name)
            checked += 1
            if checked % 1000 == 0:
                print('VERIFY', checked, '/', len(data['files']), flush=True)
    assert seen == set(data['files'])
    return checked

if args.action in ['plan', 'create']:
    assert not archive.exists() and not index.exists(), '拒絕覆寫封存檔'
    tracked = subprocess.check_output(['git', '-c', 'safe.directory='+str(root), '-C', str(root), 'ls-files', '-z']).split(b'\0')
    tracked_paths = {os.fsdecode(name) for name in tracked if name}
    pinned = set()
    # 保留文件直接引用的現有檔案，讓既有文件連結繼續可用。
    pattern = re.compile(r'workplace/[^\s`"\'<>()[\]|]+')
    for name in tracked:
        if not name or not name.endswith(b'.md'):
            continue
        p = root/os.fsdecode(name)
        for token in pattern.findall(p.read_text(errors='replace')):
            rel = unquote(token.split('#')[0]).rstrip('.,;，。；：')
            candidate = root/rel
            if candidate.is_file() and not candidate.is_symlink():
                pinned.add(rel)
    keep_suffix = {'.json', '.jsonl', '.log', '.md', '.sav', '.sve', '.i64', '.id0', '.id1', '.id2', '.nam', '.til', '.dat'}
    keep_prefix = retention_prefixes()
    selected, kept = {}, []
    progress, last = 0, time.monotonic()
    for parent, dirs, files in os.walk(work, followlinks=False):
        dirs.sort()
        for name in sorted(files):
            p = Path(parent)/name
            rel = str(p.relative_to(root))
            if p.is_symlink():
                continue
            if not p.is_file():
                kept.append(rel)
                continue
            if p.stat().st_uid != 1000 or p.stat().st_gid != 1000 or p.parent.stat().st_uid != 1000 or not (p.parent.stat().st_mode & stat.S_IWUSR) or rel in tracked_paths or rel in pinned or p.suffix.lower() in keep_suffix or 'save-import' in p.parts or any(rel.startswith(prefix) for prefix in keep_prefix):
                kept.append(rel)
                continue
            sig = signature(p)
            selected[rel] = {'signature': sig, 'disk_bytes': p.stat().st_blocks*512}
            if args.action == 'create':
                selected[rel]['sha256'] = sha(p)
                assert signature(p) == sig
                progress += sig[1]
                if time.monotonic()-last > 20:
                    print('INDEXED_BYTES', progress, 'FILES', len(selected), flush=True)
                    last = time.monotonic()
    data = {'format': 'standard tar.gz with content deduplication via tar hardlink entries',
            'date': '2026-10-26', 'python_version': os.sys.version.split()[0],
            'restore_note': 'restore copies duplicate members into independent files; it does not create filesystem hardlinks',
            'archive': str(archive.relative_to(root)), 'files': selected,
            'retained_loose_files': kept, 'direct_document_targets_retained': sorted(pinned),
            'selected_disk_bytes': sum(r['disk_bytes'] for r in selected.values()),
            'selected_logical_bytes': sum(r['signature'][1] for r in selected.values())}
    print(json.dumps({'selected_files': len(selected), 'retained_files': len(kept), 'pinned_files': len(pinned), 'selected_disk_bytes': data['selected_disk_bytes']}, ensure_ascii=False), flush=True)
    if args.action == 'create':
        seen = {}
        partial = archive.with_suffix('.gz.partial')
        assert not partial.exists()
        last = time.monotonic()
        with tarfile.open(partial, 'w:gz', compresslevel=1, format=tarfile.PAX_FORMAT) as tf:
            for i, (rel, row) in enumerate(selected.items()):
                p = root/rel
                assert signature(p) == row['signature']
                info = tarfile.TarInfo(rel)
                info.uid = info.gid = 1000
                info.mode = row['signature'][3]
                info.mtime = row['signature'][2]/1_000_000_000
                key = row['sha256']
                row['stored_as'] = seen.setdefault(key, rel)
                if row['stored_as'] != rel:
                    info.type = tarfile.LNKTYPE
                    info.linkname = row['stored_as']
                    tf.addfile(info)
                else:
                    info.size = row['signature'][1]
                    with p.open('rb') as f:
                        tf.addfile(info, f)
                if time.monotonic()-last > 20:
                    print('ARCHIVED', i+1, '/', len(selected), 'BYTES', partial.stat().st_size, flush=True)
                    last = time.monotonic()
        os.replace(partial, archive)
        data['archive_sha256'] = sha(archive)
        data['archive_bytes'] = archive.stat().st_size
        data['unique_contents'] = len(seen)
        print('VERIFY_BEGIN', flush=True)
        data['verified_files'] = verify(data)
        data['result'] = 'VERIFIED'
        write_index(data)
        print('ARCHIVE_VERIFIED', data['archive_bytes'], data['verified_files'], flush=True)
else:
    data = json.loads(index.read_text())
    if args.action == 'verify':
        print('VERIFIED_FILES', verify(data), flush=True)
    elif args.action == 'prune':
        assert data['result'] == 'VERIFIED'
        assert sha(archive) == data['archive_sha256']
        tracked = subprocess.check_output(['git', '-c', 'safe.directory='+str(root), '-C', str(root), 'ls-files', '-z']).split(b'\0')
        assert not {os.fsdecode(name) for name in tracked if name} & set(data['files'])
        keep_prefix = retention_prefixes()
        retained = [rel for rel in data['files'] if any(rel.startswith(prefix) for prefix in keep_prefix)]
        retained_set = set(retained)
        to_remove = {rel: row for rel, row in data['files'].items() if rel not in retained_set}
        last = time.monotonic()
        for count, (rel, row) in enumerate(to_remove.items(), 1):
            p = root/rel
            assert os.access(p.parent, os.W_OK | os.X_OK), str(p.parent)
            assert signature(p) == row['signature'] and sha(p) == row['sha256'], str(p)
            if time.monotonic()-last > 20:
                print('PRUNE_CHECKED', count, '/', len(to_remove), flush=True)
                last = time.monotonic()
        for rel in to_remove:
            (root/rel).unlink()
        data['additional_retained_files'] = retained
        data['retained_loose_files'] = sorted(set(data['retained_loose_files']) | set(retained))
        # 保留目錄及符號連結，使原本的文件目錄入口仍可開啟。
        assert all((root/p).is_file() for p in data['direct_document_targets_retained'])
        assert all((root/p).exists() for p in data['retained_loose_files'])
        data['result'] = 'PRUNED'
        data['pruned_files'] = len(to_remove)
        write_index(data)
        print('PRUNED_FILES', data['pruned_files'], flush=True)
    else:
        assert args.destination is not None, '請明示 --destination'
        destination = args.destination.resolve()
        assert destination.is_dir()
        assert sha(archive) == data['archive_sha256']
        wanted = set(args.path) if args.path else set(data['files'])
        assert wanted and wanted <= set(data['files'])
        needed = {data['files'][p]['stored_as'] for p in wanted}
        uses = {}
        for p in wanted:
            key = data['files'][p]['stored_as']
            uses[key] = uses.get(key, 0) + 1
        remaining = set(wanted)
        cache_root = destination/'workplace' if (destination/'workplace').is_dir() else destination
        with tempfile.TemporaryDirectory(prefix='.evidence-restore-', dir=cache_root) as scratch:
            sources = {}
            with tarfile.open(archive, 'r|gz') as tf:
                for member in tf:
                    if member.name not in data['files']:
                        raise ValueError(member.name)
                    row = data['files'][member.name]
                    if member.isfile() and member.name in needed:
                        temp = Path(scratch)/row['sha256']
                        with tf.extractfile(member) as src, temp.open('xb') as out:
                            shutil.copyfileobj(src, out, 1024*1024)
                        assert sha(temp) == row['sha256']
                        sources[member.name] = temp
                    if member.name not in wanted:
                        continue
                    target = destination/member.name
                    assert target.resolve().is_relative_to(destination)
                    assert not any(p.is_symlink() for p in target.parents if p != destination.parent)
                    target.parent.mkdir(parents=True, exist_ok=True)
                    if target.exists():
                        assert target.is_file() and sha(target) == row['sha256'], '拒絕覆寫不同內容：'+str(target)
                    else:
                        with sources[row['stored_as']].open('rb') as src, target.open('xb') as out:
                            shutil.copyfileobj(src, out, 1024*1024)
                        assert sha(target) == row['sha256']
                        target.chmod(row['signature'][3])
                        os.utime(target, ns=(row['signature'][2], row['signature'][2]))
                    remaining.remove(member.name)
                    key = row['stored_as']
                    uses[key] -= 1
                    if uses[key] == 0:
                        sources.pop(key).unlink()
                    count = len(wanted)-len(remaining)
                    if len(wanted) <= 20:
                        print('RESTORED', member.name, flush=True)
                    elif count % 1000 == 0 or not remaining:
                        print('RESTORED_FILES', count, '/', len(wanted), flush=True)
                    if not remaining:
                        break
        assert not remaining
