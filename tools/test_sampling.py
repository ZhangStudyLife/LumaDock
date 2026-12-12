from pathlib import Path
import runpy
import unittest

scoped = runpy.run_path(str(Path(__file__).with_name("summarize-alpha6.py")))["scoped"]

class ProcessScope(unittest.TestCase):
    def test_recycled_parent_does_not_claim_older_processes_or_gpu(self):
        def process(pid,parent,start):
            return dict(IDProcess=pid,CreatingProcessID=parent,ElapsedTime=start)
        root=process(11,1,100)
        valid=process(14,11,112)
        old=process(22,14,10)
        other=process(24,22,115)
        engine=dict(Name="pid_24_luid_1_phys_0_eng_1")
        sample=dict(processes=[root,other,old,valid],gpuMemory=[engine],engines=[engine])
        clean=scoped([sample])[0]
        self.assertEqual(clean['processes'],[root,valid])
        self.assertEqual(clean['engines'],[])
        self.assertEqual(clean['gpuMemory'],[])
        replacement=process(11,1,234)
        with self.assertRaises(ValueError):
            scoped([sample,dict(sample,processes=[replacement])])
