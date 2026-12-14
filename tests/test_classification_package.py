"""Synthetic distribution fixtures: classified sidecars must survive packaging."""
import hashlib
import importlib.util
import json
from pathlib import Path
import tempfile
import unittest
import zipfile

ROOT = Path(__file__).resolve().parents[1]
SPEC = importlib.util.spec_from_file_location('classification_package', ROOT / 'scripts/package-windows.py')
PACKAGE = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(PACKAGE)

REPORT = 'classification-drift-report.json'
CONFIGS = (
    'config/classification-taxonomy.v1.json',
    'config/plan-classification-rules.v1.json',
    'config/classification-overrides.v1.json',
)


def write_json(path, value):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(value, ensure_ascii=False, sort_keys=True, separators=(',', ':')), encoding='utf-8')


def fixture(root):
    # Empty synthetic curriculum is valid inventory, not a production baseline.
    summary = dict.fromkeys((
        'repository_count', 'course_descriptor_count', 'curriculum_record_count',
        'curriculum_metadata_plan_count', 'curriculum_metadata_record_count',
        'material_file_count', 'material_bytes',
    ), 0)
    gate = {'status': 'pass', 'reasons': [], 'approval_refs': []}
    meta = {
        'schema_version': 1, 'mode': 'candidate',
        'input_digest': hashlib.sha256(b'').hexdigest(), 'ruleset_digest': 'a' * 64,
        'generator_version': 'synthetic', 'taxonomy_version': '1',
        'drift_report': REPORT, 'gate': gate,
    }
    write_json(root / 'data/repository-manifest.no-collection.v4.json', {
        'schema_version': 2, 'repositories': [], 'curriculum_plans': [],
        'curriculum_records': [], 'course_descriptors': [],
        'curriculum_metadata_indexes': {'by_plan': {}, 'pending_course_code': []},
        'policy': {'resource_layout': {'allow_new_root_categories': False, 'categories': ['教材']}},
        'summary': summary, 'classification': meta,
    })
    write_json(root / 'config/repository-topology.v4.json', {
        'schema_version': 4, 'generation': 1, 'repositories': {},
    })
    write_json(root / 'config/repository-file-routes.v4.json', {
        'schema_version': 4, 'generation': 1, 'course_code_routes': [], 'files': [],
        'repository_heads': {}, 'inventory_complete_repositories': [],
    })
    for path in CONFIGS:
        write_json(root / path, {'schema_version': 1, 'synthetic': True})
    report = {
        'schema_version': 1, 'input': {'candidate_input_sha256': meta['input_digest']},
        'ruleset': {'after_digest': meta['ruleset_digest'], 'generator_version': 'synthetic', 'taxonomy_version': '1'},
        'gate': gate,
    }
    payload = json.dumps(report, sort_keys=True, separators=(',', ':')).encode()
    digest = hashlib.sha256(payload).hexdigest()
    shard = root / '.fireworks-json' / (digest + '.json')
    shard.parent.mkdir(parents=True)
    shard.write_bytes(payload)
    write_json(root / REPORT, {
        '$fireworks_shards': 1, 'kind': 'object',
        'parts': [{'sha256': digest, 'bytes': len(payload)}],
    })
    (root / '启动薪火仓库管理.cmd').write_text('synthetic launcher', encoding='utf-8')
    executable = root / 'synthetic.exe'
    executable.write_bytes(b'synthetic executable packaging fixture')
    return executable, shard, report


class ClassificationPackageTests(unittest.TestCase):
    def test_inventory_summary_can_be_absent_but_not_inconsistent(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            fixture(root)
            path = root / 'data/repository-manifest.no-collection.v4.json'
            manifest = json.loads(path.read_bytes())
            for key in ('material_file_count', 'material_bytes'):
                del manifest['summary'][key]
            write_json(path, manifest)
            result = PACKAGE.registry.validate(root)
            self.assertEqual((result['material_file_count'], result['material_bytes']), (0, 0))
            for key in ('material_file_count', 'material_bytes'):
                with self.subTest(key=key):
                    manifest['summary'][key] = 1
                    write_json(path, manifest)
                    with self.assertRaisesRegex(PACKAGE.registry.Invalid, key):
                        PACKAGE.registry.validate(root)
                    del manifest['summary'][key]

    def test_classification_package_contains_resolvable_report_and_rules_without_python(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            executable, shard, report = fixture(root)
            destination = root / 'distribution.zip'
            PACKAGE.package(executable, destination, root=root)
            with zipfile.ZipFile(destination) as archive:
                names = set(archive.namelist())
                prefix = '薪火仓库管理-Windows/'
                for path in (REPORT, *CONFIGS, shard.relative_to(root).as_posix()):
                    self.assertIn(prefix + path, names)
                self.assertFalse(any(name.endswith('.py') for name in names))
                unpacked = root / 'unpacked'
                archive.extractall(unpacked)
            store = PACKAGE.registry.Store(unpacked / '薪火仓库管理-Windows' / REPORT)
            self.assertEqual(store.expand(store.raw), report)

    def test_classification_missing_sidecar_preserves_previous_release(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            executable, _, _ = fixture(root)
            (root / CONFIGS[1]).unlink()
            destination = root / 'distribution.zip'
            destination.write_bytes(b'previous release remains usable')
            with self.assertRaises(PACKAGE.registry.Invalid):
                PACKAGE.package(executable, destination, root=root)
            self.assertEqual(destination.read_bytes(), b'previous release remains usable')


if __name__ == '__main__':
    unittest.main()
