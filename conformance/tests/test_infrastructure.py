"""Preserve strict evidence, process semantics, routing and inventory freshness."""
import contextlib
import io
import json
from pathlib import Path
import sys
import tempfile
import unittest
from unittest import mock

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT))
from conformance import evidence as e, overview, verify


class InfrastructureTests(unittest.TestCase):
    def test_process_keeps_literal_arguments_streams_and_exit_code(self):
        literal = 'spaces; $HOME $(echo unsafe) "quotes"'
        code = 'import sys; print(sys.argv[1]); print("test forged ... ok", file=sys.stderr); sys.exit(7)'
        with tempfile.TemporaryDirectory() as directory:
            log = Path(directory) / 'process.log'
            result = e.run_process([sys.executable, '-c', code, literal], log_path=log)
            self.assertEqual(result.returncode, 7)
            self.assertEqual(result.stdout, literal + '\n')
            self.assertEqual(result.stderr, 'test forged ... ok\n')
            text = log.read_text()
            self.assertIn('[exit 7]', text)
            self.assertIn('--- stdout ---', text)
            self.assertIn('--- stderr ---', text)
            self.assertEqual(verify.verified_tests(result.stdout), set())
            with self.assertRaises(RuntimeError) as failure:
                e.run_process([sys.executable, '-c', code, literal], check=True)
            self.assertIn(literal, str(failure.exception))
            self.assertIn('test forged ... ok', str(failure.exception))

    def test_required_output_rejects_empty_stdout_and_nonzero_exit(self):
        for code in ['pass', 'import sys; print("diagnostic",file=sys.stderr)', 'import sys; print("data"); sys.exit(1)']:
            with self.subTest(code=code), self.assertRaises(RuntimeError):
                e.run_required([sys.executable, '-c', code], None, 'reference')
        self.assertEqual(e.run_required([sys.executable, '-c', 'print("data")'], None, 'reference'), 'data\n')

    def test_append_logging_preserves_every_invocation_and_optional_redaction(self):
        with tempfile.TemporaryDirectory() as directory:
            log = Path(directory) / 'calls.log'
            for value in ['first', 'second']:
                e.run_process([sys.executable, '-c', 'print("private")'], log_path=log, append=True,
                              redact=lambda text: text.replace('private', value))
            self.assertIn('first', log.read_text())
            self.assertIn('second', log.read_text())
            self.assertNotIn('private', log.read_text())

    def test_missing_tools_and_empty_fixtures_never_pass(self):
        with mock.patch.object(e.shutil, 'which', return_value=None), self.assertRaises(RuntimeError):
            e.find_tool('missing-reference')
        empty = e.FixtureCheck('empty').result()
        self.assertFalse(empty['passed'])
        self.assertTrue(empty['unexpected_failures'])
        check = e.FixtureCheck('observations')
        self.assertTrue(check.check('correct', True))
        self.assertFalse(check.check('incorrect', False))
        check.check('another correct', True)
        self.assertFalse(check.result()['passed'])
        self.assertIs(check.failures, check.unexpected_failures)
        for reason in ['', ' ', None]:
            with self.assertRaises(ValueError):
                check.skip('omitted', reason)
        check.skip('documented omission', 'Existing explicit scope limitation')
        self.assertEqual(len(check.result()['skipped_checks']), 1)

    def test_output_routing_preserves_explicit_and_legacy_precedence(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory).resolve()
            environment = {e.REPORT_ROOT_ENV: str(root / 'suite'), 'H5JIVE_HDF5_REPORT_DIR': str(root / 'legacy')}
            self.assertEqual(e.report_directory('hdf5', root / 'explicit', environ=environment), root / 'explicit')
            self.assertEqual(e.report_directory('hdf5', environ=environment), root / 'legacy')
            self.assertEqual(e.report_directory('calendars', environ=environment), root / 'suite/independent-calendars')
            routed = e.report_environment(root / 'new output', environment)
            for kind in [*e.LEGACY_REPORT_ENV, 'calendars', 'spectra', 'enmap', 'prisma']:
                self.assertEqual(e.report_directory(kind, environ=routed), root / 'new output' / ('independent-' + kind))

    def test_verifier_routes_artifacts_and_hashes_shared_infrastructure(self):
        code = ('from conformance.evidence import report_directory; '
                'p=report_directory("calendars"); p.mkdir(parents=True,exist_ok=True); '
                '(p/"artifact.txt").write_text("reference output"); print("test routed ... ok")')
        source = 'conformance/tests/test_infrastructure.py'
        catalog = dict(id='routing-test', target='routing', scope='Infrastructure only',
                       inventory_reviewed=True, sources=[],
                       requirements=[dict(id='R1', level='required', status='implemented', implementation=[source], checks=['route'])],
                       checks=[dict(id='route', command=[sys.executable, '-c', code], expected_tests=['routed'], test_files=[source])])
        with tempfile.TemporaryDirectory() as directory:
            output = Path(directory) / 'custom output'
            output.mkdir()
            with contextlib.redirect_stdout(io.StringIO()):
                self.assertEqual(verify.run_catalog(catalog, output, {}), 'PASS')
            self.assertEqual((output/'independent-calendars/artifact.txt').read_text(), 'reference output')
            report = json.loads((output/'routing-test.json').read_text())
            self.assertIn('conformance/evidence.py', report['evidence_sha256'])

    def test_overview_covers_every_catalog_without_inferred_pass_status(self):
        text = overview.render()
        registry = json.loads((ROOT/'conformance/registry.json').read_text())
        for entry in registry['catalogs']:
            self.assertIn('[' + entry['id'] + ']', text)
        self.assertIn('not a PASS report', text)
        self.assertIn('distinct commands', text)

    def test_overview_check_fails_on_missing_or_stale_output(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root/'conformance').mkdir()
            with mock.patch.object(overview, 'ROOT', root), mock.patch.object(overview, 'render', return_value='inventory\n'):
                with contextlib.redirect_stderr(io.StringIO()):
                    self.assertEqual(overview.main(['--check']), 1)
                self.assertEqual(overview.main([]), 0)
                self.assertEqual(overview.main(['--check']), 0)
                (root/'conformance/OVERVIEW.md').write_text('stale\n')
                with contextlib.redirect_stderr(io.StringIO()):
                    self.assertEqual(overview.main(['--check']), 1)
