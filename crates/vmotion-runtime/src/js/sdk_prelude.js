(function(g) {
  "use strict";

  const TAG_ALIASES = {
    video: "Video",
    section: "Section",
    audio: "Audio",
    text: "Text",
    shape2d: "Shape2D",
    repeater2d: "Repeater2D",
    path2d: "Path2D",
    mathcurve2d: "MathCurve2D",
    mattegroup: "MatteGroup",
    scene3d: "Scene3D",
    pointcloud: "PointCloud",
    wireframe: "Wireframe",
    mesh3d: "Mesh3D",
    cardring: "CardRing",
    cardtexture: "CardTexture",
    canvas: "Canvas",
    shader: "Shader",
    postfx: "PostFX",
    videoclip: "VideoClip",
    nlesequence: "NleSequence",
    music: "Music",
    model3d: "Model3D",
    python: "PythonLayer",
    pythonlayer: "PythonLayer",
    web: "WebLayer",
    weblayer: "WebLayer",
    group: "Group",
    image: "Image2D",
    image2d: "Image2D",
    glasspanel: "GlassPanel",
    fragment: "__vmotion_Fragment"
  };

  const FRAGMENT_TAG = "__vmotion_Fragment";

  function normalizeTag(type) {
    if (typeof type === "function" && type.__vmotionTag) {
      return type.__vmotionTag;
    }
    if (typeof type === "string") {
      if (type === FRAGMENT_TAG) return FRAGMENT_TAG;
      const lower = type.toLowerCase();
      return TAG_ALIASES[lower] || type;
    }
    return type;
  }

  function makeVNode(type, props, key) {
    const p = props && typeof props === "object" ? props : {};
    const resolvedKey = key !== undefined ? key : (p.key !== undefined ? p.key : null);
    return {
      $$vmotion: 1,
      type: normalizeTag(type),
      props: p,
      key: resolvedKey
    };
  }

  g.__vmotion_Fragment = FRAGMENT_TAG;
  g.__vmotion_jsx = function(type, props, key) {
    return makeVNode(type, props, key);
  };
  g.__vmotion_jsxs = function(type, props, key) {
    return makeVNode(type, props, key);
  };
  g.__vmotion_jsxDEV = function(type, props, key, _isStatic, source) {
    const p = props && typeof props === "object" ? Object.assign({}, props) : {};
    if (source && !p.__source) {
      p.__source = {
        file: source.fileName || source.file || "",
        line: source.lineNumber || source.line || 1,
        col: source.columnNumber || source.col || 1
      };
    }
    return makeVNode(type, p, key);
  };

  // Register all 27 built-in Vmotion PascalCase components + Fragment on globalThis
  const BUILTIN_TAGS = [
    "Video", "Section", "Audio", "Text", "Shape2D", "Repeater2D", "Path2D",
    "MathCurve2D", "MatteGroup", "Scene3D", "PointCloud", "Wireframe", "Mesh3D",
    "CardRing", "CardTexture", "Canvas", "Shader", "PostFX", "VideoClip",
    "NleSequence", "Music", "Model3D", "PythonLayer", "WebLayer", "Group",
    "Image2D", "GlassPanel"
  ];
  for (let i = 0; i < BUILTIN_TAGS.length; i++) {
    const tagName = BUILTIN_TAGS[i];
    const ctor = function(props) {
      return makeVNode(tagName, props, props && props.key);
    };
    ctor.__vmotionTag = tagName;
    g[tagName] = ctor;
  }
  g.Fragment = FRAGMENT_TAG;

  // Deterministic math helpers
  function clamp(v, min, max) {
    return v < min ? min : (v > max ? max : v);
  }
  function lerp(a, b, t) {
    return a + (b - a) * t;
  }
  function smoothstep(edge0, edge1, x) {
    if (Math.abs(edge1 - edge0) < 1e-7) return x >= edge1 ? 1 : 0;
    const t = clamp((x - edge0) / (edge1 - edge0), 0, 1);
    return t * t * (3 - 2 * t);
  }

  // Exact SplitMix64 deterministic PRNG matching vmotion_core::DeterministicRng
  const MASK64 = 0xffffffffffffffffn;
  const GAMMA64 = 0x9e3779b97f4a7c15n;
  const MUL1 = 0xbf58476d1ce4e5b9n;
  const MUL2 = 0x94d049bb133111ebn;
  const FORK_MUL = 0xd6e8feb86659fd93n;

  function hashSeedToU64(seed) {
    if (typeof seed === "bigint") return seed & MASK64;
    if (typeof seed === "number") {
      if (!Number.isFinite(seed)) return 0n;
      return BigInt(Math.trunc(seed)) & MASK64;
    }
    const s = String(seed === undefined || seed === null ? "" : seed);
    let h = 0xcbf29ce484222325n;
    for (let i = 0; i < s.length; i++) {
      h ^= BigInt(s.charCodeAt(i));
      h = (h * 0x100000001b3n) & MASK64;
    }
    return h;
  }

  function splitmixNext(stateRef) {
    stateRef.s = (stateRef.s + GAMMA64) & MASK64;
    let z = stateRef.s;
    z = ((z ^ (z >> 30n)) * MUL1) & MASK64;
    z = ((z ^ (z >> 27n)) * MUL2) & MASK64;
    return (z ^ (z >> 31n)) & MASK64;
  }

  function seedRandom(seed) {
    const stateRef = { s: hashSeedToU64(seed) };
    function nextFloat() {
      const u = splitmixNext(stateRef);
      return Number(u >> 40n) * (1.0 / 16777216.0);
    }
    const fn = function() { return nextFloat(); };
    fn.next = nextFloat;
    fn.u32 = function() {
      return Number(splitmixNext(stateRef) >> 32n) >>> 0;
    };
    fn.range = function(min, max) {
      return min + (max - min) * nextFloat();
    };
    fn.int = function(min, max) {
      const lo = Math.ceil(min);
      const hi = Math.floor(max);
      if (hi <= lo) return lo;
      const span = hi - lo + 1;
      return lo + (fn.u32() % span);
    };
    fn.gaussian = function() {
      const u1 = Math.max(nextFloat(), 1e-7);
      const u2 = nextFloat();
      return Math.sqrt(-2.0 * Math.log(u1)) * Math.cos(Math.PI * 2.0 * u2);
    };
    fn.pick = function(items) {
      if (!items || items.length === 0) return undefined;
      return items[fn.u32() % items.length];
    };
    fn.fork = function(salt) {
      const domain = hashSeedToU64(salt);
      const tmp = { s: (stateRef.s ^ ((domain * FORK_MUL) & MASK64)) & MASK64 };
      return seedRandom(splitmixNext(tmp));
    };
    return fn;
  }

  // Easing functions matching @vmotion/sdk + standard quad/cubic/quart/expo/back/elastic/bounce
  const c1 = 1.70158;
  const c2 = c1 * 1.525;
  const c3 = c1 + 1;
  const c4 = (2 * Math.PI) / 3;
  const c5 = (2 * Math.PI) / 4.5;

  function outBounce(t) {
    t = clamp(t, 0, 1);
    const n1 = 7.5625;
    const d1 = 2.75;
    if (t < 1 / d1) return n1 * t * t;
    if (t < 2 / d1) { t -= 1.5 / d1; return n1 * t * t + 0.75; }
    if (t < 2.5 / d1) { t -= 2.25 / d1; return n1 * t * t + 0.9375; }
    t -= 2.625 / d1;
    return n1 * t * t + 0.984375;
  }

  function cubicBezier(x1, y1, x2, y2) {
    const cx = 3 * x1;
    const bx = 3 * (x2 - x1) - cx;
    const ax = 1 - cx - bx;
    const cy = 3 * y1;
    const by = 3 * (y2 - y1) - cy;
    const ay = 1 - cy - by;
    return function(t) {
      t = clamp(t, 0, 1);
      if (t <= 0) return 0;
      if (t >= 1) return 1;
      let u = t;
      for (let i = 0; i < 8; i++) {
        const x = ((ax * u + bx) * u + cx) * u - t;
        const dx = (3 * ax * u + 2 * bx) * u + cx;
        if (Math.abs(x) < 1e-6) break;
        if (Math.abs(dx) < 1e-6) break;
        u = clamp(u - x / dx, 0, 1);
      }
      return ((ay * u + by) * u + cy) * u;
    };
  }

  const ease = {
    hold: function(t) { return t >= 1 ? 1 : 0; },
    linear: function(t) { return clamp(t, 0, 1); },
    inQuad: function(t) { t = clamp(t, 0, 1); return t * t; },
    outQuad: function(t) { t = clamp(t, 0, 1); return 1 - (1 - t) * (1 - t); },
    inOutQuad: function(t) { t = clamp(t, 0, 1); return t < 0.5 ? 2 * t * t : 1 - Math.pow(-2 * t + 2, 2) / 2; },
    inCubic: function(t) { t = clamp(t, 0, 1); return t * t * t; },
    outCubic: function(t) { t = clamp(t, 0, 1); return 1 - Math.pow(1 - t, 3); },
    inOutCubic: function(t) { t = clamp(t, 0, 1); return t < 0.5 ? 4 * t * t * t : 1 - Math.pow(-2 * t + 2, 3) / 2; },
    inQuart: function(t) { t = clamp(t, 0, 1); return t * t * t * t; },
    outQuart: function(t) { t = clamp(t, 0, 1); return 1 - Math.pow(1 - t, 4); },
    inOutQuart: function(t) { t = clamp(t, 0, 1); return t < 0.5 ? 8 * t * t * t * t : 1 - Math.pow(-2 * t + 2, 4) / 2; },
    inExpo: function(t) { t = clamp(t, 0, 1); return t <= 0 ? 0 : Math.pow(2, 10 * t - 10); },
    outExpo: function(t) { t = clamp(t, 0, 1); return t >= 1 ? 1 : 1 - Math.pow(2, -10 * t); },
    inOutExpo: function(t) {
      t = clamp(t, 0, 1);
      if (t <= 0) return 0;
      if (t >= 1) return 1;
      return t < 0.5 ? Math.pow(2, 20 * t - 10) / 2 : (2 - Math.pow(2, -20 * t + 10)) / 2;
    },
    inBack: function(t) { t = clamp(t, 0, 1); return c3 * t * t * t - c1 * t * t; },
    outBack: function(t) { t = clamp(t, 0, 1); return 1 + c3 * Math.pow(t - 1, 3) + c1 * Math.pow(t - 1, 2); },
    inOutBack: function(t) {
      t = clamp(t, 0, 1);
      return t < 0.5
        ? (Math.pow(2 * t, 2) * ((c2 + 1) * 2 * t - c2)) / 2
        : (Math.pow(2 * t - 2, 2) * ((c2 + 1) * (t * 2 - 2) + c2) + 2) / 2;
    },
    inElastic: function(t) {
      t = clamp(t, 0, 1);
      if (t <= 0) return 0;
      if (t >= 1) return 1;
      return -Math.pow(2, 10 * t - 10) * Math.sin((t * 10 - 10.75) * c4);
    },
    outElastic: function(t) {
      t = clamp(t, 0, 1);
      if (t <= 0) return 0;
      if (t >= 1) return 1;
      return Math.pow(2, -10 * t) * Math.sin((t * 10 - 0.75) * c4) + 1;
    },
    inOutElastic: function(t) {
      t = clamp(t, 0, 1);
      if (t <= 0) return 0;
      if (t >= 1) return 1;
      return t < 0.5
        ? -(Math.pow(2, 20 * t - 10) * Math.sin((20 * t - 11.125) * c5)) / 2
        : (Math.pow(2, -20 * t + 10) * Math.sin((20 * t - 11.125) * c5)) / 2 + 1;
    },
    inBounce: function(t) { return 1 - outBounce(1 - clamp(t, 0, 1)); },
    outBounce: outBounce,
    inOutBounce: function(t) {
      t = clamp(t, 0, 1);
      return t < 0.5 ? (1 - outBounce(1 - 2 * t)) / 2 : (1 + outBounce(2 * t - 1)) / 2;
    },
    smoothstep: smoothstep,
    cubicBezier: cubicBezier,
    clamp: clamp,
    lerp: lerp
  };
  ease.easeInOutCubic = ease.inOutCubic;
  ease.easeInExpo = ease.inExpo;
  ease.easeOutExpo = ease.outExpo;
  ease.backOut = ease.outBack;

  function resolveEaseFn(e) {
    if (typeof e === "function") return e;
    if (!e || e === "linear") return ease.linear;
    if (e === "ease_in_out_cubic") return ease.inOutCubic;
    if (e === "ease_out_expo") return ease.outExpo;
    if (e === "ease_in_expo") return ease.inExpo;
    if (e === "back_out") return ease.outBack;
    if (e === "smoothstep") return function(t) { return smoothstep(0, 1, t); };
    return typeof ease[e] === "function" ? ease[e] : ease.linear;
  }

  ease.remap = function(value, inRange, outRange, options) {
    const opts = options || {};
    const doClamp = opts.clamp !== false;
    const easeFn = resolveEaseFn(opts.easing);
    const n = Math.min(inRange.length, outRange.length);
    if (n < 2) return outRange[0] || 0;
    if (value <= inRange[0]) {
      if (doClamp) return outRange[0];
      const u = (value - inRange[0]) / ((inRange[1] - inRange[0]) || 1e-6);
      return lerp(outRange[0], outRange[1], u);
    }
    if (value >= inRange[n - 1]) {
      if (doClamp) return outRange[n - 1];
      const u = (value - inRange[n - 2]) / ((inRange[n - 1] - inRange[n - 2]) || 1e-6);
      return lerp(outRange[n - 2], outRange[n - 1], u);
    }
    for (let i = 0; i < n - 1; i++) {
      const a = inRange[i];
      const b = inRange[i + 1];
      if (value >= a && value <= b) {
        const rawT = Math.abs(b - a) < 1e-9 ? 0 : (value - a) / (b - a);
        const t = easeFn(doClamp ? clamp(rawT, 0, 1) : rawT);
        return lerp(outRange[i], outRange[i + 1], t);
      }
    }
    return outRange[n - 1];
  };

  ease.spring = function(clockOrSeconds, options) {
    const opts = options || {};
    const tRaw = typeof clockOrSeconds === "number"
      ? clockOrSeconds
      : (clockOrSeconds && typeof clockOrSeconds.seconds === "number" ? clockOrSeconds.seconds : 0);
    const from = opts.from !== undefined ? opts.from : 0;
    const to = opts.to !== undefined ? opts.to : 1;
    const start = opts.start !== undefined ? opts.start : 0;
    const dt = tRaw - start;
    if (dt <= 0) return from;
    const mass = Math.max(opts.mass !== undefined ? opts.mass : 1, 1e-4);
    const omega = opts.stiffness !== undefined
      ? Math.sqrt(Math.max(opts.stiffness, 1e-4) / mass)
      : Math.max(opts.frequency !== undefined ? opts.frequency : 24, 0.1);
    const damping = Math.max(opts.damping !== undefined ? opts.damping : 8.5, 0.05);
    const env = Math.exp(-damping * dt);
    const osc = Math.cos(omega * dt) + (damping / omega) * Math.sin(omega * dt);
    return to - (to - from) * env * osc;
  };

  // Active timeline context state for beat(), timecode(), useClock(), useAudio()
  g.__vmotion_state = {
    bpm: 120,
    beatOffset: 0,
    beatsPerBar: 4,
    fps: 60,
    clock: null,
    audio: null
  };

  function beat(index, bpm, offsetSec) {
    const b = bpm !== undefined ? bpm : (g.__vmotion_state.bpm || 120);
    const off = offsetSec !== undefined ? offsetSec : (g.__vmotion_state.beatOffset || 0);
    return off + (Number(index) * 60.0) / Math.max(b, 1e-3);
  }

  function beatClock(clock, bpm, offsetSec, beatsPerBar) {
    const sec = typeof clock === "number" ? clock : (clock ? clock.seconds : 0);
    const b = bpm !== undefined ? bpm : (g.__vmotion_state.bpm || 120);
    const off = offsetSec !== undefined ? offsetSec : (g.__vmotion_state.beatOffset || 0);
    const bpb = Math.max(beatsPerBar !== undefined ? beatsPerBar : (g.__vmotion_state.beatsPerBar || 4), 1);
    const pos = Math.max(0, ((sec - off) * b) / 60.0);
    const idx = Math.floor(pos);
    const phase = pos - idx;
    return {
      bpm: b,
      beat: pos,
      index: idx,
      phase: phase,
      bar: Math.floor(idx / bpb),
      beatInBar: idx % bpb,
      pulse: Math.exp(-phase * 6.0),
      onset: 0
    };
  }

  function timecode(input, fps) {
    if (typeof input === "number") return Number.isFinite(input) ? input : 0;
    if (typeof input !== "string") return 0;
    const s = input.trim();
    if (!s) return 0;
    const activeFps = fps || g.__vmotion_state.fps || 60;
    const beatMatch = /^beat\s*\(\s*([-+]?\d*\.?\d+)\s*\)$/i.exec(s);
    if (beatMatch) {
      return beat(parseFloat(beatMatch[1]));
    }
    if (s.endsWith("ms")) {
      const v = parseFloat(s.slice(0, -2));
      return Number.isFinite(v) ? v / 1000.0 : 0;
    }
    if (s.endsWith("s")) {
      const v = parseFloat(s.slice(0, -1));
      return Number.isFinite(v) ? v : 0;
    }
    if (s.endsWith("f")) {
      const v = parseFloat(s.slice(0, -1));
      return Number.isFinite(v) ? v / activeFps : 0;
    }
    const parts = s.split(":");
    if (parts.length === 2) {
      return (parseFloat(parts[0]) || 0) * 60 + (parseFloat(parts[1]) || 0);
    }
    if (parts.length === 3) {
      return (parseFloat(parts[0]) || 0) * 3600 + (parseFloat(parts[1]) || 0) * 60 + (parseFloat(parts[2]) || 0);
    }
    if (parts.length === 4) {
      return (parseFloat(parts[0]) || 0) * 3600
        + (parseFloat(parts[1]) || 0) * 60
        + (parseFloat(parts[2]) || 0)
        + (parseFloat(parts[3]) || 0) / activeFps;
    }
    const num = parseFloat(s);
    return Number.isFinite(num) ? num : 0;
  }

  function formatTimecode(seconds, fps) {
    const f = fps || g.__vmotion_state.fps || 60;
    const total = Math.max(0, Number(seconds) || 0);
    const hh = Math.floor(total / 3600);
    const mm = Math.floor((total % 3600) / 60);
    const ss = Math.floor(total % 60);
    const ff = Math.floor((total - Math.floor(total)) * f + 1e-6);
    const pad = function(n) { return n < 10 ? "0" + n : "" + n; };
    return pad(hh) + ":" + pad(mm) + ":" + pad(ss) + ":" + pad(ff);
  }

  // Linear-light HDR color helpers matching vmotion_core::HdrColor
  function srgbToLinear(c) {
    const v = clamp(c, 0, 1);
    return v <= 0.04045 ? v / 12.92 : Math.pow((v + 0.055) / 1.055, 2.4);
  }

  function hdr(r, gCh, b, a) {
    return { r: Number(r) || 0, g: Number(gCh) || 0, b: Number(b) || 0, a: a !== undefined ? Number(a) : 1.0 };
  }

  function hex(color, emission) {
    const mult = emission !== undefined ? Number(emission) : 1.0;
    const s = String(color || "#ffffff").trim().replace(/^#/, "");
    let r = 1, gCh = 1, b = 1, a = 1;
    if (s.length === 3 || s.length === 4) {
      r = parseInt(s[0] + s[0], 16) / 255;
      gCh = parseInt(s[1] + s[1], 16) / 255;
      b = parseInt(s[2] + s[2], 16) / 255;
      if (s.length === 4) a = parseInt(s[3] + s[3], 16) / 255;
    } else if (s.length === 6 || s.length === 8) {
      r = parseInt(s.slice(0, 2), 16) / 255;
      gCh = parseInt(s.slice(2, 4), 16) / 255;
      b = parseInt(s.slice(4, 6), 16) / 255;
      if (s.length === 8) a = parseInt(s.slice(6, 8), 16) / 255;
    }
    return {
      r: srgbToLinear(r) * mult,
      g: srgbToLinear(gCh) * mult,
      b: srgbToLinear(b) * mult,
      a: clamp(a, 0, 1)
    };
  }

  function parseColorRgba(c) {
    if (c === undefined || c === null) return [1, 1, 1, 1];
    if (typeof c === "string") {
      const h = hex(c, 1.0);
      return [h.r, h.g, h.b, h.a];
    }
    if (Array.isArray(c)) {
      return [Number(c[0]) || 0, Number(c[1]) || 0, Number(c[2]) || 0, c.length > 3 ? Number(c[3]) : 1];
    }
    if (typeof c === "object") {
      return [Number(c.r) || 0, Number(c.g) || 0, Number(c.b) || 0, c.a !== undefined ? Number(c.a) : 1];
    }
    return [1, 1, 1, 1];
  }

  function mixColor(a, b, t) {
    const ca = parseColorRgba(a);
    const cb = parseColorRgba(b);
    const u = clamp(t, 0, 1);
    return {
      r: lerp(ca[0], cb[0], u),
      g: lerp(ca[1], cb[1], u),
      b: lerp(ca[2], cb[2], u),
      a: lerp(ca[3], cb[3], u)
    };
  }

  function defineVideo(mod) { return mod; }
  function useClock() { return g.__vmotion_state.clock; }
  function useAudio() { return g.__vmotion_state.audio; }

  // PostFX pass builders matching @vmotion/sdk
  function hdrBloom(options) { return Object.assign({ kind: "hdr_bloom", enabled: true }, options || {}); }
  function waterReflection(options) { return Object.assign({ kind: "water_reflection", enabled: true }, options || {}); }
  function crtScanlines(options) { return Object.assign({ kind: "crt_scanlines" }, options || {}); }
  function pvStylize(options) { return Object.assign({ kind: "pv_stylize" }, options || {}); }
  function colorGrade3Way(options) { return Object.assign({ kind: "color_3way" }, options || {}); }
  function lut3d(src, strength) { return { kind: "lut_3d", src: src, strength: strength !== undefined ? strength : 1.0 }; }

  g.clamp = clamp;
  g.lerp = lerp;
  g.smoothstep = smoothstep;
  g.seedRandom = seedRandom;
  g.ease = ease;
  g.beat = beat;
  g.beatClock = beatClock;
  g.timecode = timecode;
  g.formatTimecode = formatTimecode;
  g.hdr = hdr;
  g.hex = hex;
  g.mixColor = mixColor;
  g.defineVideo = defineVideo;
  g.useClock = useClock;
  g.useAudio = useAudio;
  g.hdrBloom = hdrBloom;
  g.waterReflection = waterReflection;
  g.crtScanlines = crtScanlines;
  g.pvStylize = pvStylize;
  g.colorGrade3Way = colorGrade3Way;
  g.lut3d = lut3d;
  g.__vmotion_parseColorRgba = parseColorRgba;
})(globalThis);
