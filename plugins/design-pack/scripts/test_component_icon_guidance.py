"""Written-contract and synthetic declaration guards, not UI/pixel testing."""
from pathlib import Path
import copy
import unittest
from outcome_test_support import SyntheticOutcomeCase, outcome_fixture, add_requirement

ROOT = Path(__file__).resolve().parents[1]
CONTRACTS = {
    'components.md': ('framework-neutral', 'shipped behavior', 'draft design proposal',
                      'controlled/uncontrolled ownership', 'least invasive supported layer',
                      'primitive → semantic → component', 'actual production components',
                      'representative downstream composition', 'Own alignment in the shared component',
                      'actual text baselines', 'transition breakpoint'),
    'iconography.md': ('Separate semantic meaning from artwork', 'native use size',
                       'The glyph is not the hit target', 'Classify directionality by meaning',
                       'accessible name', 'license notices', 'not a mandate',
                       'Automated name or mapping checks cannot establish recognizability',
                       'actual ink bounds', 'optical center', 'symbol–wordmark lockups'),
    'interface-craft.md': ('Declare anchors', 'Inspect at use size', 'Check geometry independently',
                           'Stress the relationship', 'Repair the owner', 'unreported surfaces',
                           'Confirm the check rejects a known wrong case'),
}

class WrittenContracts(unittest.TestCase):
    def test_guidance_boundaries(self):
        for name, cues in CONTRACTS.items():
            text = (ROOT / 'skills/design-pack/references' / name).read_text()
            for cue in cues:
                with self.subTest(name=name, cue=cue): self.assertIn(cue, text)

    def test_routes_from_existing_production(self):
        for name in ('methods', 'interface', 'screen-production', 'brand-system',
                     'elements', 'interface-craft'):
            text = (ROOT / 'skills/design-pack/references' / (name + '.md')).read_text()
            for target in ('components.md', 'iconography.md'):
                with self.subTest(name=name, target=target): self.assertIn('](' + target + ')', text)

    def test_alignment_route_is_direct_and_reachable(self):
        root = ROOT / 'skills/design-pack'
        self.assertIn('](references/interface-craft.md#alignment-pass)', (root / 'SKILL.md').read_text())
        for name in ('components', 'iconography', 'screen-production', 'product-evolution'):
            self.assertIn('](interface-craft.md#alignment-pass)', (root / 'references' / (name + '.md')).read_text())

    def test_interface_source_roles_and_fallbacks(self):
        refs = ROOT / 'skills/design-pack/references'
        method = (refs / 'interface.md').read_text()
        for boundary in ('Apple Human Interface Guidelines', 'Meta Astryx',
                         'visual identity first', 'opaque equivalent',
                         'when motion is reduced', 'silently adopting another design system'):
            self.assertIn(boundary, method)
        for name in ('screen-production.md', 'components.md', 'iconography.md'):
            guidance = (refs / name).read_text()
            self.assertIn('Apple', guidance)
            self.assertIn('Meta Astryx', guidance)


class ComponentIconDeclarations(SyntheticOutcomeCase):
    axes = ('component-behavior', 'icon-meaning', 'icon-optical-fit', 'icon-accessibility')

    def fixture(self):
        data = outcome_fixture()
        for axis in self.axes:
            add_requirement(data, axis, instruction='Synthetic brief requires ' + axis,
                            observation='Synthetic declaration only; no UI or icon inspected.')
        return data

    def test_complete_declared_record(self):
        self.assertEqual(self.result(), [])

    def test_each_required_axis_blocks_ready_independently(self):
        original = copy.deepcopy(self.data)
        for axis in self.axes:
            for result in ('fail', 'untested', None):
                self.data = copy.deepcopy(original)
                if result is None: self.remove_check(axis)
                else: self.check_for(axis)['result'] = result
                with self.subTest(axis=axis, result=result): self.assertTrue(self.result())

    def test_honest_rework_is_valid(self):
        self.data['status'] = 'rework'
        self.check_for('icon-optical-fit')['result'] = 'fail'
        self.assertEqual(self.result(), [])

    def test_task_can_have_no_icon_requirement(self):
        self.data = outcome_fixture()
        self.assertEqual(self.result(), [])

class AlignmentDeclarations(SyntheticOutcomeCase):
    def fixture(self):
        data = outcome_fixture()
        add_requirement(data, 'anchor', instruction='Synthetic toolbar label centers differ by -2 CSS px intentionally.',
                        observation='Synthetic declared layout positions; no UI measured.')
        req = data['requirements'][-1]
        req.update(category='alignment', alignment=dict(axis='y', reference='label center',
                   target='icon slot center', unit='CSS px', offset=-2, tolerance=.5))
        self.find_anchor(data)['geometry'] = dict(unit='CSS px', reference_position=20, target_position=18)
        add_requirement(data, 'optical', instruction='Synthetic independent optical fit requirement.',
                        observation='Synthetic declared optical fit only.')
        return data

    @staticmethod
    def find_anchor(data):
        return next(item for item in data['checks'] if item['requirement_id'] == 'anchor')

    def test_intentional_signed_offset_and_zero_anchor(self):
        self.assertEqual(self.result(), [])
        self.check_for('anchor')['geometry'].update(reference_position=0, target_position=-2.5)
        self.assertEqual(self.result(), [])

    def test_out_of_tolerance_despite_declared_pass(self):
        self.check_for('anchor')['geometry']['target_position'] = 21
        self.assertTrue(self.result())

    def test_missing_positions_wrong_units_and_boolean_rejected(self):
        for change in ({'target_position': None}, {'unit': 'points'}, {'reference_position': True}):
            with self.subTest(change=change):
                self.data = self.fixture()
                self.check_for('anchor')['geometry'].update(change)
                self.assertTrue(self.result())
        del self.check_for('anchor')['geometry']
        self.assertTrue(self.result())

    def test_no_use_size_view_rejected(self):
        self.data['views'][0]['scale'] = 'detail'
        self.assertTrue(self.result())

    def test_invalid_contract_rejected(self):
        for change in ({'tolerance': -1}, {'axis': 'z'}, {'target': 'label center'}, {'offset': None}):
            self.data = self.fixture()
            self.data['requirements'][-2]['alignment'].update(change)
            with self.subTest(change=change): self.assertTrue(self.result())

    def test_geometry_does_not_replace_optical_fit_or_unchecked_sibling(self):
        self.check_for('optical')['result'] = 'fail'
        self.assertTrue(self.result())
        self.data = self.fixture()
        self.data['requirements'][-2]['targets'].append(dict(artifact_id='sample', location='adjacent sibling'))
        self.assertTrue(self.result())

    def test_honest_failed_and_untested_in_rework(self):
        self.data['status'] = 'rework'
        self.check_for('anchor')['result'] = 'fail'
        self.check_for('anchor')['geometry']['target_position'] = 21
        self.assertEqual(self.result(), [])
        self.check_for('anchor').update(result='not-tested', view_ids=[])
        self.assertEqual(self.result(), [])
        self.data['status'] = 'ready-for-user-review'
        self.assertTrue(self.result())


if __name__ == '__main__': unittest.main()
