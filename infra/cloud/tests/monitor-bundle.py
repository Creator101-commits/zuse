#!/usr/bin/env python3
"""The cloud Desktop archive: fixed members, verified digests, fixed install paths."""
import importlib.util
import io
import json
from pathlib import Path
import stat
import sys
import tarfile
import tempfile
import unittest

SCRIPT = Path(__file__).resolve().parents[1] / 'monitor-bundle.py'
spec = importlib.util.spec_from_file_location('monitor_bundle', SCRIPT)
tool = importlib.util.module_from_spec(spec)
spec.loader.exec_module(tool)
NATIVE = Path(sys.executable).resolve()


class MonitorBundleTest(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        self.archive = self.root / 'monitor.tar'
        tool.archive(NATIVE, NATIVE, self.archive)

    def rewrite(self, change):
        """Re-pack the archive's members after `change(members)`."""
        with tarfile.open(self.archive) as tar:
            members = {info.name: tar.extractfile(info).read() for info in tar}
        change(members)
        out = self.root / 'changed.tar'
        with tarfile.open(out, 'w') as tar:
            for name, data in members.items():
                info = tarfile.TarInfo(name)
                info.size = len(data)
                tar.addfile(info, io.BytesIO(data))
        return out

    def test_archive_is_deterministic_and_verifies(self):
        again = self.root / 'again.tar'
        tool.archive(NATIVE, NATIVE, again)
        self.assertEqual(self.archive.read_bytes(), again.read_bytes())
        result = tool.verify(self.archive)
        self.assertEqual(result['monitorVersion'], 1)
        self.assertEqual(set(result['files']), set(tool.MEMBERS))
        with self.assertRaisesRegex(ValueError, 'new_archive_path'):
            tool.archive(NATIVE, NATIVE, self.archive)

    def test_every_installed_program_and_asset_comes_from_the_checkout(self):
        with tarfile.open(self.archive) as tar:
            names = tar.getnames()
            monitor = tar.extractfile('bin/zuse-monitor').read()
        self.assertEqual(sorted(names), sorted([*tool.MEMBERS, tool.MANIFEST]))
        self.assertEqual(monitor, (tool.MONITOR / 'guest/zuse-monitor').read_bytes())
        # The certification check stops the display it started.
        self.assertIn(b'"stop"', monitor)
        script = (tool.MONITOR / 'guest/zuse-monitor').read_text()
        self.assertIn('serve.pid', script)

    def test_compiled_programs_must_be_native(self):
        text = self.root / 'script'
        text.write_text('#!/bin/sh\n')
        with self.assertRaisesRegex(ValueError, 'native_monitor_program'):
            tool.archive(text, NATIVE, self.root / 'bad.tar')

    def test_tampered_extra_or_missing_members_are_rejected(self):
        cases = {
            'digest': lambda m: m.__setitem__('lib/control.py', b'print("changed")\n'),
            'extra': lambda m: m.__setitem__('../../etc/passwd', b'x'),
            'missing': lambda m: m.pop('bin/zuse-apps'),
            'manifest': lambda m: m.__setitem__(tool.MANIFEST, json.dumps(dict(schema=1, monitorVersion=2, files={})).encode()),
        }
        for name, change in cases.items():
            with self.subTest(name=name), self.assertRaisesRegex(ValueError, 'monitor_archive'):
                tool.verify(self.rewrite(change))
        garbage = self.root / 'garbage.tar'
        garbage.write_bytes(b'not a tar')
        with self.assertRaisesRegex(ValueError, 'monitor_archive_invalid'):
            tool.verify(garbage)

    def test_install_places_each_file_at_its_fixed_path_with_its_mode(self):
        target = self.root / 'root'
        target.mkdir()
        result = tool.install(self.archive, target)
        self.assertIn('/usr/local/bin/zuse-monitor', result['installed'])
        for name, (path, mode, _) in tool.MEMBERS.items():
            installed = target / path.lstrip('/')
            self.assertEqual(stat.S_IMODE(installed.stat().st_mode), mode, name)
        for directory in ('usr/local/lib/poof', 'usr/local/share/zuse-monitor'):
            self.assertEqual(stat.S_IMODE((target / directory).stat().st_mode), 0o755)
        # A symlink planted at a destination is never written through.
        link = target / 'usr/local/bin/zuse-apps'
        link.unlink()
        link.symlink_to(self.root / 'elsewhere')
        with self.assertRaisesRegex(ValueError, 'symlink'):
            tool.install(self.archive, target)
        self.assertFalse((self.root / 'elsewhere').exists())


if __name__ == '__main__':
    unittest.main()
