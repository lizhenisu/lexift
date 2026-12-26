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

    def test_concurrent_preparation_keeps_both_orders_and_exact_total(self):
        for mode in (None, "baseline", "low-power", "output"):
            step = 4 if mode else 3
            lines = timeline(mode)
            for i in range(24):
                # The host and worker start concurrently. First return
                # buffers, then race the reply at each host checkpoint.
                read = 81 + i
                sent = 29 if i % 3 else read + 1
                done = read + 5 if i % 2 else read - 3
                host = [0,1,2,3,4,8,18,20,25,sent,sent+1,sent+2,max(sent+3,done),read,read+10,read+20]
                lines[2+i*step] = f"controller-v2 {i+1} " + " ".join(map(str, host))
            with self.assertRaises(ValueError):
                prep.parse(lines)
            lines[-2:-2] = ["probe held 25 96 105000 27000", "probe retried 26 96 97000 28000",
                             "probe held 27 120 109000 27000", "probe retried 28 120 96000 29000"]
            rows = prep.parse(lines)
            report = prep.explain(rows)
            self.assertEqual(report["p95_sample"],23)
            self.assertEqual(report["p95_path_us"]["d3d11_device"],4.3)
            self.assertEqual(report["parallel"]["spawn_call"]["median_us"],1.0)
            self.assertEqual(rows[0]["critical_ticks"]["host_after_ready"],4)
            self.assertEqual(rows[1]["critical_ticks"]["host_after_ready"],5)
            self.assertEqual(rows[2]["parallel_ticks"]["await_ready_after_host"],3)
            self.assertEqual(rows[2]["critical_ticks"]["host_after_ready"],0)
            self.assertNotIn("video_buffers", report["critical"])
            self.assertIn("video_buffers", report["parallel"])
            for row in rows:
                self.assertEqual(sum(row["critical_ticks"].values()), row["timeline_ticks"])
            for line, column, word in [(2, 0, "controller"), (2+step, 0, "controller"),
                                       (2, 12, "27"), (2, 14, "120"), (2, 15, "60"),
                                       (3, 2, "6"), (3, 4, "24"), (3, 15, "90")]:
                bad = lines.copy()
                parts = bad[line].split()
                parts[column] = word
                bad[line] = " ".join(parts)
                with self.subTest(mode=mode, line=line, column=column), self.assertRaises(ValueError):
                    prep.parse(bad)

    def test_cancellation_is_distinct_from_the_five_second_timeout(self):
        lines = ["probe held 25 96 3000000 1500000", "probe retried 26 96 97000 28000",
                 "probe held 27 120 109000 27000", "probe retried 28 120 96000 29000"]
        self.assertEqual([r["route"] for r in prep.interruptions(lines)], ["held", "retried"]*2)
        for bad in (lines[1:], lines[::-1], lines + lines[-1:], lines[:2]*2):
            with self.assertRaises(ValueError):
                prep.interruptions(bad)
        for column, word in [(0, "old"), (1, "retried"), (2, "26"), (3, "120"), (4, "3000001"),
                             (5, "0"), (5, "1500001"), (5, "5000000"), (5, "-1"), (5, "25 extra")]:
            fields = lines[0].split()
            fields[column] = word
            with self.assertRaises(ValueError):
                prep.interruptions([" ".join(fields)] + lines[1:])
        with self.assertRaises(ValueError):
            v1 = timeline()
            prep.parse(v1[:-2] + lines + v1[-2:])

    def test_concurrent_preparation_keeps_worker_unarmed_until_ready(self):
        base = prep.ROOT / "crates/recorder"
        job = (base / "src/windows/job.rs").read_text("utf8")
        initialize = job[job.index("fn initialize("):job.index("fn fail(")]
        ordered = ["self.request.validate()", "exclusions(&self.request)", "self.begin_capture(gate)",
                   "Runtime::missing_for_test()", "pending.verify_exit()", "Runtime::start()", ".validate(w, h", "self.allocate_frames(",
                   "self.accept_capture(pending)", "Phase::Ready", "Notice::Prepared("]
        offsets = [initialize.index(name) for name in ordered]
        self.assertEqual(offsets, sorted(offsets))
        for operation in ["Writer::new(", "authorize(", ".bind(", ".start("]:
            self.assertNotIn(operation, initialize)
        diagnostic = (base / "examples/record_probe/preparation.rs").read_text("utf8")
        self.assertIn('points("controller-v2"', diagnostic)
        self.assertIn("profile_wait_for_test(request,listener)?.blocked()", "".join(diagnostic.split()))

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
                  "if measure_only", "opening::commands(events, None", "Ok(Wake::Bound(",
                  "if measure_only || target.is_some()", "authority.grant(BIND,", "target = Some(item)",
                  "Ok(Wake::Authorize(", "if measure_only || op == BIND || time < clock",
                  "authority.grant(op,", "drop(active.take())", "transition::can_reuse()",
                  "device.bind()", "device.start("]
        matches=[bridge.index(x,enter) for x in ordering]
        self.assertEqual(matches,sorted(matches))
        self.assertIn(".stderr(Stdio::null())",bridge)
        self.assertNotIn("PeekNamedPipe",bridge)
        self.assertIn("let mut data = [0; 56]",bridge)
        self.assertIn("let mut bytes = [0; 24]",bridge)
        self.assertIn("let measure_only = profile.is_some();", bridge)
        worker = bridge[enter:bridge.index("let mut opening = false;", enter)]
        arming = worker[worker.index("if !measure_only"):worker.index("admitted = Some(at)")]
        self.assertIn("opening::commands(events.clone(), Some(at)", arming)
        self.assertIn("[CAN_BIND, 0, at]", arming)
        self.assertIn("opening::PREPARE_TIMEOUT", bridge)
        opening = source("src/windows/bridge/opening.rs")
        self.assertIn("PREPARE_TIMEOUT: Duration = Duration::from_secs(5)", opening)
        self.assertIn("Authority::Prepared(start).grant(BIND, time, now)?", opening)
        self.assertIn("if !measured", opening)
        self.assertIn("at >= self.armed_at && at <= now()", opening)
        steps = ["first.take()", "if op == BIND", "early_binding(permit, time, now)",
                 "capture::Target::bind_requested(", "Wake::Bound(time, item)"]
        marks = [opening.index(phase) for phase in steps]
        self.assertEqual(marks, sorted(marks))
        self.assertIn("command != BIND && self.device_wait.is_some()", bridge)
        job=source("src/windows/job.rs")
        self.assertLess(job.index("if self.prepare_only"),job.index("Writer::new("))
        begin = job[job.index("(Phase::Ready, Control::Start)"):job.index("(Phase::Recording, Control::Pause)")]
        order = [begin.index(phase) for phase in ("exclusions(&self.request)", "capture.bind()",
                                                  "Writer::new(", "self.authorize(gate, false)")]
        self.assertEqual(order, sorted(order))
        target = source("src/windows/capture.rs")
        authorize = job[job.index("fn authorize("):job.index("fn allocate_frames(")]
        gates = [authorize.index(k) for k in ("check_device(true)", "exclusions(&self.request)?", ".authorize(finishing)")]
        self.assertEqual(gates, sorted(gates))
        binding = target[target.index("impl Target {"):target.index("impl Device {")]
        direct = target[target.index("fn bind("):target.index("fn start(")]
        self.assertIn("Target::bind_requested(", direct)
        self.assertIn("Some(self.monitor)", direct)
        self.assertIn("if before.0.is_null()", target)
        self.assertEqual(target.count("Dpi::physical()?"), 2)
        marks = [binding.index(k) for k in ("Dpi::physical()?", "checked_display(roi, bounds)?", "expected.is_some_and(",
                                              "runtime::keep_code_loaded()?", "Self::open(",
                                              "interop.CreateForWindow(super::guarded::window(info.rcMonitor)?)")]
        self.assertEqual(marks, sorted(marks))
        self.assertIn("target.monitor_identity != self.monitor.0 as usize", target)
        self.assertIn("self.monitor_info()?", target[target.index("fn start("):])
        for forbidden in ("StartCapture(", "create_pool(", "CreateCaptureSession("):
            for block in (binding, direct, opening):
                self.assertNotIn(forbidden, block)
        for block in (binding, direct):
            self.assertNotIn(".read(", block)
        gates = [target.index(k) for k in ("let preferred = minimum_power();", "on_selected()?;",
                                            "prefer_then_default(preferred.as_deref(), open)?")]
        self.assertEqual(gates, sorted(gates))
        self.assertIn("let graphics = open(explicit.as_deref())?", target)
        fence = source("src/windows/bridge/transition.rs")
        self.assertIn("LOAD_LIBRARY_SEARCH_SYSTEM32", fence)
        self.assertIn("DCompositionWaitForCompositorClock", fence)
        self.assertNotIn("#[link(", fence)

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
