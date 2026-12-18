(function(g) {
  "use strict";

  function makeSectionClock(parentClock, startSec, durSec, sectionId) {
    const fps = parentClock.fps;
    const localSec = Math.max(0, parentClock.globalSeconds - startSec);
    const localDur = Math.max(durSec, 1e-6);
    const localDurFrames = Math.max(1, Math.round(localDur * fps));
    const localFrame = Math.max(0, Math.round(localSec * fps));
    const progress = localDur > 0 ? Math.min(1, Math.max(0, localSec / localDur)) : 0;
    return {
      frame: localFrame,
      durationFrames: localDurFrames,
      duration: localDur,
      seconds: localSec,
      globalFrame: parentClock.globalFrame,
      globalSeconds: parentClock.globalSeconds,
      progress: progress,
      fps: fps,
      fpsRational: parentClock.fpsRational,
      width: parentClock.width,
      height: parentClock.height,
      aspect: parentClock.aspect,
      seed: parentClock.seed,
      sectionId: sectionId || parentClock.sectionId,
      audio: parentClock.audio
    };
  }

  function resolveNode(node, activeClock, audio, sectionOffsetSec, collectAllAudio, rootFn, depth) {
    if (depth > 128) {
      throw new Error("JSX component recursion depth limit (128) exceeded");
    }
    if (node === null || node === undefined || typeof node === "boolean") {
      return null;
    }
    if (typeof node === "string" || typeof node === "number") {
      return { kind: "text", text: String(node) };
    }
    if (Array.isArray(node)) {
      const out = [];
      for (let i = 0; i < node.length; i++) {
        const c = resolveNode(node[i], activeClock, audio, sectionOffsetSec, collectAllAudio, rootFn, depth + 1);
        if (c !== null) {
          if (Array.isArray(c)) {
            for (let j = 0; j < c.length; j++) out.push(c[j]);
          } else {
            out.push(c);
          }
        }
      }
      return out;
    }
    if (typeof node !== "object" || node.$$vmotion !== 1) {
      return null;
    }

    let type = node.type;
    const props = node.props || {};

    // Prevent infinite self-recursion when a user writes:
    //   export default function Video(clock) { return <Video>...</Video>; }
    // where lexical scoping binds `<Video>` to `rootFn` instead of `globalThis.Video`.
    if (type === rootFn && typeof type === "function" && type.name && g[type.name] && g[type.name].__vmotionTag) {
      type = g[type.name].__vmotionTag;
    }

    // Expand user-defined function components with active useClock()/useAudio()
    if (typeof type === "function") {
      const prevClock = g.__vmotion_state.clock;
      const prevAudio = g.__vmotion_state.audio;
      g.__vmotion_state.clock = activeClock;
      g.__vmotion_state.audio = audio;
      let rendered;
      try {
        rendered = type(props);
      } finally {
        g.__vmotion_state.clock = prevClock;
        g.__vmotion_state.audio = prevAudio;
      }
      const res = resolveNode(rendered, activeClock, audio, sectionOffsetSec, collectAllAudio, rootFn, depth + 1);
      // Propagate call-site __source if the returned element lacks one
      if (res && !Array.isArray(res) && res.kind === "element" && !res.source && props.__source) {
        res.source = props.__source;
      }
      return res;
    }

    // Fragment: flatten children
    if (type === g.__vmotion_Fragment) {
      return resolveNode(props.children, activeClock, audio, sectionOffsetSec, collectAllAudio, rootFn, depth + 1);
    }

    const tag = String(type);
    const outProps = {};
    let binaryCanvas = null;
    let binaryBuffers = null;
    let matteChild = null;
    let sectionActive = true;
    let childClock = activeClock;
    let nextOffsetSec = sectionOffsetSec;

    if (tag === "Section") {
      const startSec = g.timecode(props.start !== undefined ? props.start : 0, activeClock.fps);
      const absStart = sectionOffsetSec + startSec;
      let durSec;
      if (props.duration !== undefined) {
        durSec = g.timecode(props.duration, activeClock.fps);
      } else if (props.end !== undefined) {
        durSec = Math.max(0, g.timecode(props.end, activeClock.fps) - startSec);
      } else {
        durSec = Math.max(0, activeClock.duration - absStart);
      }
      const absEnd = absStart + durSec;
      const t = activeClock.globalSeconds;
      sectionActive = t >= absStart - 1e-6 && t < absEnd - 1e-6;
      nextOffsetSec = absStart;
      childClock = makeSectionClock(activeClock, absStart, durSec, props.id);
      outProps.__absStartSec = absStart;
      outProps.__absEndSec = absEnd;
      outProps.__durationSec = durSec;
      outProps.__active = sectionActive;
    }

    const keys = Object.keys(props);
    for (let i = 0; i < keys.length; i++) {
      const k = keys[i];
      if (k === "children" || k === "__source" || k === "key") continue;
      const v = props[k];
      if (tag === "Canvas" && k === "draw" && typeof v === "function") {
        if (sectionActive && props.enabled !== false) {
          const cw = Number(props.width) || activeClock.width;
          const ch = Number(props.height) || activeClock.height;
          const canvasCtx = g.__vmotion_createCanvasContext(cw, ch);
          const prevClock = g.__vmotion_state.clock;
          const prevAudio = g.__vmotion_state.audio;
          g.__vmotion_state.clock = activeClock;
          g.__vmotion_state.audio = audio;
          try {
            v(canvasCtx, activeClock, audio);
          } finally {
            g.__vmotion_state.clock = prevClock;
            g.__vmotion_state.audio = prevAudio;
          }
          binaryCanvas = canvasCtx._finish();
        }
        continue;
      }
      if (tag === "MatteGroup" && k === "matte") {
        matteChild = resolveNode(v, activeClock, audio, sectionOffsetSec, false, rootFn, depth + 1);
        continue;
      }
      if (v instanceof Float32Array || v instanceof Uint32Array || v instanceof Uint8Array) {
        if (!binaryBuffers) binaryBuffers = {};
        binaryBuffers[k] = v;
        continue;
      }
      if (typeof v !== "function") {
        outProps[k] = v;
      }
    }

    if (tag === "Audio") {
      const relAt = g.timecode(props.at !== undefined ? props.at : 0, activeClock.fps);
      outProps.__absAtSec = sectionOffsetSec + relAt;
    }

    let children = [];
    if (props.children !== undefined && props.children !== null) {
      if (sectionActive || collectAllAudio) {
        const resolved = resolveNode(props.children, childClock, audio, nextOffsetSec, collectAllAudio, rootFn, depth + 1);
        if (Array.isArray(resolved)) children = resolved;
        else if (resolved !== null) children = [resolved];
      }
    }

    // If Section is inactive, keep only Audio descendants (for timeline audio collection)
    if (tag === "Section" && !sectionActive) {
      children = filterAudioOnly(children);
    }

    const elem = {
      kind: "element",
      tag: tag,
      key: node.key !== undefined && node.key !== null ? String(node.key) : null,
      source: props.__source || null,
      props: outProps,
      children: children
    };
    if (binaryCanvas) elem.canvas = binaryCanvas;
    if (binaryBuffers) elem.buffers = binaryBuffers;
    if (matteChild !== null) {
      elem.matte = Array.isArray(matteChild) ? matteChild : [matteChild];
    }
    return elem;
  }

  function filterAudioOnly(nodes) {
    const out = [];
    for (let i = 0; i < nodes.length; i++) {
      const n = nodes[i];
      if (!n || n.kind !== "element") continue;
      if (n.tag === "Audio" || n.tag === "Music") {
        out.push(n);
      } else if (n.children && n.children.length > 0) {
        const sub = filterAudioOnly(n.children);
        for (let j = 0; j < sub.length; j++) out.push(sub[j]);
      }
    }
    return out;
  }

  g.__vmotion_evalRoot = function(rootFn, clock, audio, prepared, params) {
    const prevClock = g.__vmotion_state.clock;
    const prevAudio = g.__vmotion_state.audio;
    g.__vmotion_state.clock = clock;
    g.__vmotion_state.audio = audio;

    // Hybrid arg0 supports BOTH:
    //   export default function Video(clock, audio, prepared)
    //   export default function Video({ clock, audio, prepared, params })
    const hybridArg = Object.assign({}, clock, {
      clock: clock,
      audio: audio,
      prepared: prepared,
      params: params
    });

    let rawTree;
    try {
      rawTree = rootFn(hybridArg, audio, prepared, params);
    } finally {
      g.__vmotion_state.clock = prevClock;
      g.__vmotion_state.audio = prevAudio;
    }

    const resolved = resolveNode(rawTree, clock, audio, 0, true, rootFn, 0);
    if (resolved === null) return [];
    return Array.isArray(resolved) ? resolved : [resolved];
  };
})(globalThis);
