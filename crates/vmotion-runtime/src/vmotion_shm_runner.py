import importlib.util, json, mmap, struct, sys

def _main():
    shm_path, script_path, hdr_sz, stride = sys.argv[1], sys.argv[2], int(sys.argv[3]), int(sys.argv[4])
    spec = importlib.util.spec_from_file_location("vmotion_user_layer", script_path)
    if spec is None or spec.loader is None:
        raise RuntimeError(f"cannot load PythonLayer script: {script_path}")
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    render_fn = getattr(mod, "render_frame", None)
    if not callable(render_fn):
        raise RuntimeError("PythonLayer script must define render_frame(buf, width, height, frame, seconds, audio, params)")
    with open(shm_path, "r+b") as fh:
        mm = mmap.mmap(fh.fileno(), 0)
        try:
            for raw in sys.stdin:
                line = raw.strip()
                if not line:
                    continue
                req = json.loads(line)
                if req.get("cmd") == "shutdown":
                    break
                try:
                    slot, w, h = int(req["slot"]), int(req["width"]), int(req["height"])
                    nbytes = w * h * 4
                    off = hdr_sz + slot * stride
                    mv = memoryview(mm)[off : off + nbytes]
                    try:
                        res = render_fn(mv, w, h, int(req["frame"]), float(req["seconds"]), req.get("audio", {}), req.get("params", {}))
                        if res is not None and res is not mv:
                            mv[:nbytes] = memoryview(res).cast("B")[:nbytes]
                    finally:
                        mv.release()
                    struct.pack_into("<IQI", mm, 32, slot, int(req["frame"]), 1)
                    sys.stdout.write(json.dumps({"ok": True, "slot": slot, "frame": int(req["frame"])}) + "\n")
                except Exception as exc:
                    sys.stdout.write(json.dumps({"ok": False, "error": f"{type(exc).__name__}: {exc}"}) + "\n")
                sys.stdout.flush()
        finally:
            mm.close()

if __name__ == "__main__":
    _main()
