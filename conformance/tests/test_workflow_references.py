"""Guard external workflow evidence against false passes."""
import copy
import importlib.util
import json
from pathlib import Path
import sys
import subprocess
import unittest

BASE=Path(__file__).parents[1]
sys.path.insert(0,str(BASE/"independent/workflows"))
import common
spec=importlib.util.spec_from_file_location("workflow_verifier",BASE/"verify.py")
verifier=importlib.util.module_from_spec(spec);spec.loader.exec_module(verifier)


class WorkflowEvidenceTests(unittest.TestCase):
    def test_external_workflows_reject_missing_identity_empty_or_failed_assertions(self):
        for adapter in ["cftime-json","numpy-spectrum-json","enmap-json","prismaread-json"]:
            check=common.Check();check.check("independent observation",True)
            report=common.summary(adapter,{tool:"reference 1" for tool in verifier.BACKEND_ADAPTERS[adapter]}, {"fixture":check})
            request=dict(adapter=adapter,expected_tests=["fixture"])
            self.assertTrue(verifier.evaluate_check(request,0,json.dumps(report))[0])
            variants=[]
            bad=copy.deepcopy(report);bad['checker']['tools']={};variants.append(bad)
            bad=copy.deepcopy(report);bad['checks']['fixture']['assertions']=[];variants.append(bad)
            bad=copy.deepcopy(report);bad['checks']['fixture']['assertions'][0]['passed']=False;variants.append(bad)
            bad=copy.deepcopy(report);bad['checks']['fixture']['possible_points']=0;variants.append(bad)
            for bad in variants:
                self.assertFalse(verifier.evaluate_check(request,0,json.dumps(bad))[0])

    def test_future_unfinished_coverage_cannot_be_hidden_by_passing_reference_checks(self):
        catalog=verifier.load_catalog(BASE/'scientific/independent-workflows/requirements.json')
        self.assertTrue(all(r['status']=='implemented' for r in catalog['requirements']))
        catalog['requirements'][0]['status']='in_progress'
        self.assertEqual(verifier.classify(catalog,{c['id']:{'passed':True} for c in catalog['checks']})[0],'INCOMPLETE')

    def test_home_paths_are_sanitized(self):
        self.assertNotIn(str(Path.home()),common.private_text(str(Path.home()/'example.nc')))

    def test_real_product_input_is_never_silently_ignored(self):
        script=BASE/'independent/workflows/run.py'
        for check in ['calendars','spectra']:
            result=subprocess.run([sys.executable,str(script),'--check',check,'--input','example.he5'],capture_output=True,text=True)
            self.assertEqual(result.returncode,2)
            self.assertIn('--input is supported only',result.stderr)
