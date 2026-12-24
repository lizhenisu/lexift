"""Synthetic timing records and compile-time source guards. No desktop, media or Cargo."""
from pathlib import Path
import sys
import tomllib
import unittest

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import preparation as prep


def timeline(adapter=None):
    result=["mode Prepare"+(" "+adapter if adapter else "")]
    for i,(dpi,fps,quality) in enumerate(prep.combinations(),1):
        # The producer starts running before the controller returns from
        # spawn. Both branches meet when the configuration becomes available.
        host=[0,1,2,3,4,5,6,7,8,18,20,25,29,80+i,90+i,100+i]
        worker=[12,19,28,30,35,36,38,40,60+i,61+i,63+i,65+i,66+i,68+i]
        result.extend([f"prepare {i} {dpi} {fps} {quality} {(100+i+9)//10} 50",
                       f"controller {i} "+" ".join(map(str,host)),
                       f"producer {i} "+" ".join(map(str,worker))])
        if adapter:
            rank=int(dpi==120 and adapter=="output")
            result.append(f"r10-gpu-{adapter} {i} {rank} {1-rank} {int(rank==(dpi==120))}")
    return result+["prepared 24 released 24","passed release"]


class TraceTest(unittest.TestCase):
    def test_adapter_proof_binds_policy_request_and_actual_output(self):
        for mode in ("baseline","low-power","output"):
            good=timeline(mode)
            rows=prep.parse(good)
            self.assertTrue(all(row["adapter"]["policy"]==mode for row in rows))
            counts=prep.adapters(rows)
            self.assertEqual(counts["96"][0]["count"],12)
            self.assertEqual(counts["120"][0]["actual"]["dxgi_ordinal"],int(mode=="output"))
            for line in ("r10-gpu-default 1 0 1 1", f"r10-gpu-{mode} 2 0 1 1",
                         f"r10-gpu-{mode} 1 32 1 1", f"r10-gpu-{mode} 1 0 1 2",
                         f"r10-gpu-{mode} 1 0 2 1", f"r10-gpu-{mode} 1 0 1 1 id"):
                with self.assertRaises(ValueError):
                    prep.parse(good[:4]+[line]+good[5:])
            with self.assertRaises(ValueError):
                prep.parse(good[:4]+good[5:])
            with self.assertRaises(ValueError):
                prep.parse(["mode Prepare"]+good[1:])
            if mode!="baseline":
                with self.assertRaises(ValueError):
                    prep.parse(good[:4]+[f"r10-gpu-{mode} 1 0 0 0"]+good[5:])
        mixed=timeline("baseline")
        mixed[4]="r10-gpu-baseline 1 1 0 0"
        self.assertEqual([v["count"] for v in prep.adapters(prep.parse(mixed))["96"]],[1,11])

    def test_legacy_experiment_changes_only_the_next_dependency(self):
        sys.path.insert(0,str(HERE/"legacy"))
        import prepare
        folder=prepare.BASE/"synthetic"/"project"
        default=tomllib.loads(prepare.manifest(folder))
        self.assertEqual(default["dependencies"]["lexift-recorder"]["features"],["native-tests"])
        for name,feature in prepare.GPU.items():
            experiment=tomllib.loads(prepare.manifest(folder,name))
            self.assertEqual(experiment["dependencies"]["lexift-recorder"]["features"].pop(),feature)
            self.assertEqual(default,experiment)
        private = tomllib.loads(prepare.manifest(folder,"warp"))
        recorder = private["dependencies"]["lexift-recorder"]
        self.assertEqual(recorder["path"], "recorder")
        self.assertNotEqual(recorder["path"], default["dependencies"]["lexift-recorder"]["path"])
        recorder["path"] = default["dependencies"]["lexift-recorder"]["path"]
        self.assertEqual(default, private)
        # A software comparison is never a hardware preparation profile.
        with self.assertRaises(ValueError):
            prep.parse([line.replace("baseline", "warp") for line in timeline("baseline")])
        for bad in ("","system","WARP","warp,output","low-power,output","../invalid",False,["low-power"]):
            with self.assertRaises(ValueError):
                prepare.manifest(folder,bad)

    def test_paired_p95_is_one_observed_sample(self):
        lines=timeline()
        rows=prep.parse(lines)
        self.assertEqual(len(rows),24)
        report=prep.explain(rows)
        self.assertEqual(report["p95_sample"],23)
        self.assertEqual(report["worst_sample"],24)
        self.assertAlmostEqual(sum(report["p95_path_us"].values()),report["timeline"]["p95_us"])
        self.assertEqual(report["p95_path_us"]["d3d11_device"],4.3)
        self.assertEqual(report["parallel"]["spawn_call"]["median_us"],1.0)
        self.assertTrue(all(sum(row["critical_ticks"].values()) == row["timeline_ticks"] for row in rows))

    def test_writing_thread_may_resume_after_the_reader(self):
        lines=timeline()
        host=lines[2].split(" ")
        host[2+12]="87"
        lines[2]=" ".join(host)
        sample=prep.parse(lines)[0]
        self.assertEqual(sample["parallel_ticks"]["reply_before_write_return"],6)
        self.assertEqual(sample["parallel_ticks"]["await_ready_after_write"],0)
        self.assertEqual(sample["timeline_ticks"],101)

    def test_reject_missing_reordered_replayed_or_unretired(self):
        good=timeline()
        for bad in (good[:-1],good[1:],good[:3]+good[4:],good+good[:1],list(reversed(good))):
            with self.assertRaises(ValueError):
                prep.parse(bad)
        for line,column,value in [
                (0,1,"Matrix"),(1,1,"0"),(1,2,"120"),(1,3,"60"),(1,4,"High"),
                (1,5,"1"),(1,6,"0"),(1,6,"-1"),(1,5,"1.0"),(2,0,"producer"),(2,1,"2"),
                (2,2,"1"),(2,12,"3"),(2,14,"100"),(2,15,"30"),(2,17,"0"),
                (3,1,"3"),(3,2,"6"),(3,4,"24"),(3,10,"2"),(3,15,"99"),(-2,1,"23"),(-1,0,"failed")]:
            bad=good.copy()
            parts=bad[line].split(" ")
            parts[column]=value
            bad[line]=" ".join(parts)
            with self.subTest(line=line,column=column),self.assertRaises(ValueError):
                prep.parse(bad)
        reuse=good.copy()
        reuse[5]=good[2].replace("controller 1 ","controller 2 ")
        reuse[6]=good[3].replace("producer 1 ","producer 2 ")
        with self.assertRaises(ValueError):
            prep.parse(reuse)

    def test_source_is_a_separate_release_only_diagnostic(self):
        crate=prep.ROOT/"crates/recorder"
        manifest=tomllib.loads((crate/"Cargo.toml").read_text("utf8"))
        self.assertEqual(manifest["features"]["prepare-profile"],["native-tests"])
        self.assertEqual(manifest["features"]["native-tests"],["lexift-media/native-tests"])
        self.assertEqual(manifest["features"]["adapter-profile"],["native-tests"])
        for feature in ("adapter-output","adapter-low-power"):
            self.assertEqual(manifest["features"][feature],["native-tests","adapter-profile"])
        def source(name):
            return (crate/name).read_text("utf8")
        mode=source("examples/record_probe/preparation.rs")
        self.assertIn("profile_prepare_for_test",mode)
        self.assertIn("Notice::Retired",mode)
        for disallowed in ("Control::","self.command(",".control(","CreateForMonitor","CreateForWindow",
                           "SendMessage","visit_timeline","Writer::","Device::"):
            self.assertNotIn(disallowed,mode)
        self.assertIn('#[cfg(feature = "prepare-profile")]\nmod preparation;',source("examples/record_probe/runner.rs"))
        self.assertIn('#[cfg(feature = "prepare-profile")]\npub(crate) mod preparation;',source("src/windows/mod.rs"))
        self.assertIn('#[cfg(feature = "adapter-profile")]\nmod adapter;',source("src/windows/mod.rs"))
        self.assertIn('#[cfg(feature = "adapter-profile")]\n        None,',source("examples/wgc_probe/watch.rs"))
        adapter=source("src/windows/adapter.rs")
        for required in ("DXGI_GPU_PREFERENCE_MINIMUM_POWER","DXGI_ADAPTER_FLAG_REMOTE",
                         "DXGI_ADAPTER_FLAG_SOFTWARE","desc.Monitor == monitor","dxgi.GetAdapter()?",
                         "self.requested != Some(desc.AdapterLuid)"):
            self.assertIn(required,adapter)
        for forbidden in ("EnumWarpAdapter","DuplicateOutput","CreateForMonitor","CreateForWindow",
                          "println!","std::env","VendorId","Description","DeviceId"):
            self.assertNotIn(forbidden,adapter)
        bridge=source("src/windows/bridge.rs")
        enter=bridge.index("pub fn serve()")
        ordering=["private_parent().is_err()", "let cfg = receive_config(", "capture::Device::new(",
                  "write(&mut stdout, [READY, 0, clock])?", "profile.write(&mut stdout, clock)?",
                  "if profile.is_some()", "authority.grant(", "device.start("]
        matches=[bridge.index(x,enter) for x in ordering]
        self.assertEqual(matches,sorted(matches))
        self.assertIn(".stderr(Stdio::null())",bridge)
        self.assertNotIn("PeekNamedPipe",bridge)
        self.assertIn("let mut data = [0; 56]",bridge)
        self.assertIn("let mut bytes = [0; 24]",bridge)
        self.assertIn("Duration::from_secs(5)",bridge)
        job=source("src/windows/job.rs")
        self.assertLess(job.index("if self.prepare_only"),job.index("Writer::new("))

    def test_audit_rejects_feature_and_both_pe_encodings(self):
        sys.path.insert(0,str(HERE.parent/"distribution"))
        import graph,pe
        for feature in ("prepare-profile","adapter-profile","adapter-low-power","adapter-output"):
            with self.assertRaises(graph.AuditError):
                graph.require_production("lexift-recorder",[feature],True)
        graph.require_production("lexift-recorder",[],True)
        for marker in ("--recording-prepare-only","LXPREP01","prepared 24 released 24",
                       "r10-gpu-baseline","r10-gpu-low-power","r10-gpu-output"):
            for encoding in ("utf8","utf-16le"):
                fake=b"\0"+marker.encode(encoding)+b"\0"
                self.assertIn(marker,[m for m in pe.TEST_STRINGS if m.encode() in fake or m.encode("utf-16le") in fake])


if __name__=="__main__":
    unittest.main()
