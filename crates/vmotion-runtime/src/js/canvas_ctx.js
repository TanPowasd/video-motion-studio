(function(g) {
  "use strict";

  const parseColor = g.__vmotion_parseColorRgba;

  function blendCode(mode) {
    if (typeof mode === "number") return mode | 0;
    const s = String(mode || "alpha").toLowerCase();
    if (s === "additive" || s === "add" || s === "lighter") return 1;
    if (s === "multiply") return 2;
    if (s === "screen") return 3;
    if (s === "difference") return 4;
    return 0;
  }

  class BinaryCanvasContext {
    constructor(width, height) {
      this.width = width;
      this.height = height;
      this.globalAlpha = 1.0;
      this._blendMode = "Alpha";
      this._blendCode = 0;
      this.fillStyle = "#ffffff";
      this.strokeStyle = "#ffffff";
      this.lineWidth = 1.5;
      this.lineCap = "butt";
      this.lineJoin = "miter";
      this.miterLimit = 10.0;
      this.featherPx = 0.75;
      this.font = "24px sans-serif";
      this.textAlign = "left";
      this._lineDash = [];
      this._inPath = false;
      this._xform = [1, 0, 0, 1, 0, 0];
      this._stack = [];
      this._texts = [];
      this._images = [];

      this._capWords = 4096;
      this._buf = new ArrayBuffer(this._capWords * 4);
      this._u32 = new Uint32Array(this._buf);
      this._f32 = new Float32Array(this._buf);
      this._len = 0;
    }

    get blendMode() { return this._blendMode; }
    set blendMode(v) { this.setBlendMode(v); }

    _ensure(extraWords) {
      const needed = this._len + extraWords;
      if (needed <= this._capWords) return;
      let nextCap = this._capWords;
      while (nextCap < needed) nextCap *= 2;
      const nextBuf = new ArrayBuffer(nextCap * 4);
      const nextU32 = new Uint32Array(nextBuf);
      nextU32.set(this._u32.subarray(0, this._len));
      this._capWords = nextCap;
      this._buf = nextBuf;
      this._u32 = nextU32;
      this._f32 = new Float32Array(nextBuf);
    }

    _pushU32(v) { this._u32[this._len++] = v >>> 0; }
    _pushF32(v) { this._f32[this._len++] = v; }
    _pushColor(c, alphaMult) {
      const rgba = parseColor(c);
      const am = alphaMult !== undefined ? alphaMult : this.globalAlpha;
      this._f32[this._len++] = rgba[0];
      this._f32[this._len++] = rgba[1];
      this._f32[this._len++] = rgba[2];
      this._f32[this._len++] = rgba[3] * am;
    }
    _emitTransform() {
      this._ensure(7);
      this._pushU32(3);
      const m = this._xform;
      this._pushF32(m[0]); this._pushF32(m[1]);
      this._pushF32(m[2]); this._pushF32(m[3]);
      this._pushF32(m[4]); this._pushF32(m[5]);
    }

    setBlendMode(mode) {
      const code = blendCode(mode);
      this._blendMode = mode;
      if (code !== this._blendCode) {
        this._blendCode = code;
        this._ensure(2);
        this._pushU32(2);
        this._pushU32(code);
      }
    }

    save() {
      this._stack.push({
        globalAlpha: this.globalAlpha,
        blendMode: this._blendMode,
        blendCode: this._blendCode,
        fillStyle: this.fillStyle,
        strokeStyle: this.strokeStyle,
        lineWidth: this.lineWidth,
        lineCap: this.lineCap,
        lineJoin: this.lineJoin,
        miterLimit: this.miterLimit,
        featherPx: this.featherPx,
        font: this.font,
        textAlign: this.textAlign,
        xform: this._xform.slice()
      });
    }

    restore() {
      if (this._stack.length === 0) return;
      const s = this._stack.pop();
      this.globalAlpha = s.globalAlpha;
      this.fillStyle = s.fillStyle;
      this.strokeStyle = s.strokeStyle;
      this.lineWidth = s.lineWidth;
      this.lineCap = s.lineCap;
      this.lineJoin = s.lineJoin;
      this.miterLimit = s.miterLimit;
      this.featherPx = s.featherPx;
      this.font = s.font;
      this.textAlign = s.textAlign;
      this._xform = s.xform;
      this._emitTransform();
      if (s.blendCode !== this._blendCode) {
        this._blendCode = s.blendCode;
        this._blendMode = s.blendMode;
        this._ensure(2);
        this._pushU32(2);
        this._pushU32(s.blendCode);
      }
    }

    transform(a, b, c, d, e, f) {
      const m = this._xform;
      this._xform = [
        m[0] * a + m[2] * b,
        m[1] * a + m[3] * b,
        m[0] * c + m[2] * d,
        m[1] * c + m[3] * d,
        m[0] * e + m[2] * f + m[4],
        m[1] * e + m[3] * f + m[5]
      ];
      this._emitTransform();
    }

    setTransform(a, b, c, d, e, f) {
      this._xform = [a, b, c, d, e, f];
      this._emitTransform();
    }

    resetTransform() {
      this._xform = [1, 0, 0, 1, 0, 0];
      this._emitTransform();
    }

    translate(x, y) { this.transform(1, 0, 0, 1, x, y); }
    scale(sx, sy) { this.transform(sx, 0, 0, sy !== undefined ? sy : sx, 0, 0); }
    rotate(rad) {
      const c = Math.cos(rad), s = Math.sin(rad);
      this.transform(c, s, -s, c, 0, 0);
    }
    setLineDash(segments) { this._lineDash = Array.isArray(segments) ? segments.slice() : []; }

    clear(color) {
      this._ensure(5);
      this._pushU32(1);
      this._pushColor(color !== undefined ? color : [0, 0, 0, 1], 1.0);
    }

    clearRect(x, y, w, h) {
      this._ensure(15);
      this._pushU32(4);
      this._pushF32(x); this._pushF32(y); this._pushF32(w); this._pushF32(h);
      this._pushF32(0); this._pushF32(0); this._pushF32(0); this._pushF32(1);
      this._pushF32(0); this._pushF32(0); this._pushF32(0); this._pushF32(0);
      this._pushF32(0); this._pushF32(0.5);
    }

    fillRect(x, y, w, h) {
      this._ensure(15);
      this._pushU32(4);
      this._pushF32(x); this._pushF32(y); this._pushF32(w); this._pushF32(h);
      this._pushColor(this.fillStyle);
      this._pushF32(0); this._pushF32(0); this._pushF32(0); this._pushF32(0);
      this._pushF32(0); this._pushF32(this.featherPx);
    }

    strokeRect(x, y, w, h) {
      this._ensure(15);
      this._pushU32(4);
      this._pushF32(x); this._pushF32(y); this._pushF32(w); this._pushF32(h);
      this._pushF32(0); this._pushF32(0); this._pushF32(0); this._pushF32(0);
      this._pushColor(this.strokeStyle);
      this._pushF32(this.lineWidth); this._pushF32(this.featherPx);
    }

    rect(x, y, w, h, fill, stroke, strokeWidth) {
      if (this._inPath && fill === undefined && stroke === undefined) {
        this.moveTo(x, y);
        this.lineTo(x + w, y);
        this.lineTo(x + w, y + h);
        this.lineTo(x, y + h);
        this.closePath();
        return;
      }
      this._ensure(15);
      this._pushU32(4);
      this._pushF32(x); this._pushF32(y); this._pushF32(w); this._pushF32(h);
      this._pushColor(fill !== undefined ? fill : this.fillStyle);
      if (stroke !== undefined) {
        this._pushColor(stroke);
        this._pushF32(strokeWidth !== undefined ? strokeWidth : this.lineWidth);
      } else {
        this._pushF32(0); this._pushF32(0); this._pushF32(0); this._pushF32(0);
        this._pushF32(0);
      }
      this._pushF32(this.featherPx);
    }

    roundedRect(x, y, w, h, radii, fill, stroke, strokeWidth) {
      let r0 = 0, r1 = 0, r2 = 0, r3 = 0;
      if (typeof radii === "number") {
        r0 = r1 = r2 = r3 = radii;
      } else if (Array.isArray(radii)) {
        r0 = radii[0] || 0;
        r1 = radii[1] !== undefined ? radii[1] : r0;
        r2 = radii[2] !== undefined ? radii[2] : r0;
        r3 = radii[3] !== undefined ? radii[3] : r1;
      }
      this._ensure(19);
      this._pushU32(5);
      this._pushF32(x); this._pushF32(y); this._pushF32(w); this._pushF32(h);
      this._pushF32(r0); this._pushF32(r1); this._pushF32(r2); this._pushF32(r3);
      this._pushColor(fill !== undefined ? fill : this.fillStyle);
      if (stroke !== undefined) {
        this._pushColor(stroke);
        this._pushF32(strokeWidth !== undefined ? strokeWidth : this.lineWidth);
      } else {
        this._pushF32(0); this._pushF32(0); this._pushF32(0); this._pushF32(0);
        this._pushF32(0);
      }
      this._pushF32(this.featherPx);
    }

    circle(cx, cy, radius, fill, stroke, strokeWidth) {
      this._ensure(14);
      this._pushU32(6);
      this._pushF32(cx); this._pushF32(cy); this._pushF32(radius); this._pushF32(radius);
      this._pushColor(fill !== undefined ? fill : this.fillStyle);
      if (stroke !== undefined) {
        this._pushColor(stroke);
        this._pushF32(strokeWidth !== undefined ? strokeWidth : this.lineWidth);
      } else {
        this._pushF32(0); this._pushF32(0); this._pushF32(0); this._pushF32(0);
        this._pushF32(0);
      }
    }

    glow(cx, cy, innerRadius, outerRadius, color, falloffPower) {
      this.radialGlow(cx, cy, innerRadius, outerRadius, color, falloffPower);
    }

    radialGlow(cx, cy, innerRadius, outerRadius, color, falloffPower) {
      this._ensure(10);
      this._pushU32(7);
      this._pushF32(cx); this._pushF32(cy);
      this._pushF32(innerRadius); this._pushF32(outerRadius);
      this._pushF32(falloffPower !== undefined ? falloffPower : 2.5);
      this._pushColor(color !== undefined ? color : this.fillStyle);
    }

    polyline(points, width, color, endColor, closed) {
      if (!points || points.length < 2) return;
      const isFlat = ArrayBuffer.isView(points) || typeof points[0] === "number";
      const ptCount = isFlat ? (points.length >> 1) : points.length;
      if (ptCount < 2) return;
      this._ensure(13 + ptCount * 2);
      this._pushU32(8);
      this._pushU32(ptCount);
      this._pushU32(closed ? 1 : 0);
      this._pushF32(width !== undefined ? width : this.lineWidth);
      this._pushF32(this.featherPx);
      const startC = color !== undefined ? color : this.strokeStyle;
      this._pushColor(startC);
      this._pushColor(endColor !== undefined ? endColor : startC);
      if (isFlat && points instanceof Float32Array) {
        this._f32.set(points.subarray(0, ptCount * 2), this._len);
        this._len += ptCount * 2;
      } else if (isFlat) {
        for (let i = 0; i < ptCount * 2; i++) this._pushF32(points[i]);
      } else {
        for (let i = 0; i < ptCount; i++) {
          const p = points[i];
          this._pushF32(p[0]);
          this._pushF32(p[1]);
        }
      }
    }

    drawPolylines(points, options) {
      if (!points || points.length < 4) return;
      const opts = options || {};
      const totalPts = points.length >> 1;
      const lengths = opts.lengths || null;
      const fixedPer = opts.pointsPerLine ? (opts.pointsPerLine | 0) : 0;
      const lineCount = lengths ? lengths.length : (fixedPer > 0 ? Math.floor(totalPts / fixedPer) : 1);
      const lenWords = (fixedPer === 0 && lengths) ? lengths.length : 0;

      if (opts.blend !== undefined) this.setBlendMode(opts.blend);

      this._ensure(15 + lenWords + totalPts * 2);
      this._pushU32(9);
      this._pushU32(totalPts);
      this._pushU32(lineCount);
      this._pushU32(fixedPer);
      this._pushU32(opts.closed ? 1 : 0);
      this._pushF32(opts.width !== undefined ? opts.width : this.lineWidth);
      this._pushF32(opts.feather !== undefined ? opts.feather : this.featherPx);
      const sc = opts.color !== undefined ? opts.color : this.strokeStyle;
      this._pushColor(sc);
      this._pushColor(opts.endColor !== undefined ? opts.endColor : sc);

      if (lenWords > 0) {
        if (lengths instanceof Uint32Array) {
          this._u32.set(lengths, this._len);
          this._len += lenWords;
        } else {
          for (let i = 0; i < lenWords; i++) this._pushU32(lengths[i]);
        }
      }
      if (points instanceof Float32Array) {
        this._f32.set(points.subarray(0, totalPts * 2), this._len);
        this._len += totalPts * 2;
      } else {
        for (let i = 0; i < totalPts * 2; i++) this._pushF32(points[i]);
      }
    }

    drawParticles3D(data, options) {
      if (!data || data.length === 0) return;
      const opts = options || {};
      const stride = opts.stride || 8;
      const count = Math.floor(data.length / stride);
      if (count <= 0) return;
      const blend = opts.blend !== undefined ? blendCode(opts.blend) : 1;
      const floatCount = count * stride;

      this._ensure(9 + floatCount);
      this._pushU32(10);
      this._pushU32(count);
      this._pushU32(stride);
      this._pushU32(blend);
      this._pushF32(opts.size !== undefined ? opts.size : 0.08);
      this._pushColor(opts.color !== undefined ? opts.color : [1, 1, 1, 1], 1.0);
      if (data instanceof Float32Array) {
        this._f32.set(data.subarray(0, floatCount), this._len);
        this._len += floatCount;
      } else {
        for (let i = 0; i < floatCount; i++) this._pushF32(data[i]);
      }
    }

    drawWires3D(data, options) {
      if (!data || data.length === 0) return;
      const opts = options || {};
      const stride = opts.stride || 12;
      const count = Math.floor(data.length / stride);
      if (count <= 0) return;
      const blend = opts.blend !== undefined ? blendCode(opts.blend) : 1;
      const floatCount = count * stride;

      this._ensure(10 + floatCount);
      this._pushU32(11);
      this._pushU32(count);
      this._pushU32(stride);
      this._pushU32(blend);
      this._pushF32(opts.widthPx !== undefined ? opts.widthPx : this.lineWidth);
      this._pushF32(opts.featherPx !== undefined ? opts.featherPx : this.featherPx);
      this._pushColor(opts.color !== undefined ? opts.color : this.strokeStyle, 1.0);
      if (data instanceof Float32Array) {
        this._f32.set(data.subarray(0, floatCount), this._len);
        this._len += floatCount;
      } else {
        for (let i = 0; i < floatCount; i++) this._pushF32(data[i]);
      }
    }

    drawRadialRays(cx, cy, count, options) {
      const n = count | 0;
      if (n <= 0) return;
      const opts = options || {};
      const weights = opts.weights || null;
      const wLen = weights ? weights.length : 0;
      const blend = opts.blend !== undefined ? blendCode(opts.blend) : 1;

      this._ensure(20 + wLen);
      this._pushU32(12);
      this._pushU32(n);
      this._pushU32(wLen);
      this._pushU32(blend);
      this._pushF32(cx);
      this._pushF32(cy);
      this._pushF32(opts.innerRadius !== undefined ? opts.innerRadius : 0);
      this._pushF32(opts.outerRadius !== undefined ? opts.outerRadius : 600);
      this._pushF32(opts.startAngle !== undefined ? opts.startAngle : 0);
      this._pushF32(opts.sweepAngle !== undefined ? opts.sweepAngle : Math.PI * 2);
      this._pushF32(opts.width !== undefined ? opts.width : this.lineWidth);
      this._pushF32(opts.feather !== undefined ? opts.feather : 1.0);
      const sc = opts.color !== undefined ? opts.color : this.strokeStyle;
      this._pushColor(sc);
      this._pushColor(opts.endColor !== undefined ? opts.endColor : sc);
      if (wLen > 0) {
        if (weights instanceof Float32Array) {
          this._f32.set(weights, this._len);
          this._len += wLen;
        } else {
          for (let i = 0; i < wLen; i++) this._pushF32(weights[i]);
        }
      }
    }

    drawCubicBeziers(controlPoints, options) {
      if (!controlPoints || controlPoints.length < 8) return;
      const opts = options || {};
      const ptCount = controlPoints.length >> 1;
      if (opts.blend !== undefined) this.setBlendMode(opts.blend);

      this._ensure(14 + ptCount * 2);
      this._pushU32(13);
      this._pushU32(ptCount);
      this._pushU32(opts.closed ? 1 : 0);
      this._pushF32(opts.width !== undefined ? opts.width : this.lineWidth);
      this._pushF32(opts.feather !== undefined ? opts.feather : this.featherPx);
      this._pushF32(opts.tolerance !== undefined ? opts.tolerance : 0.35);
      const sc = opts.color !== undefined ? opts.color : this.strokeStyle;
      this._pushColor(sc);
      this._pushColor(opts.endColor !== undefined ? opts.endColor : sc);
      if (controlPoints instanceof Float32Array) {
        this._f32.set(controlPoints.subarray(0, ptCount * 2), this._len);
        this._len += ptCount * 2;
      } else {
        for (let i = 0; i < ptCount * 2; i++) this._pushF32(controlPoints[i]);
      }
    }

    beginPath() {
      this._inPath = true;
      this._ensure(1);
      this._pushU32(14);
    }

    moveTo(x, y) {
      this._inPath = true;
      this._ensure(3);
      this._pushU32(15);
      this._pushF32(x); this._pushF32(y);
    }

    lineTo(x, y) {
      this._ensure(3);
      this._pushU32(16);
      this._pushF32(x); this._pushF32(y);
    }

    quadraticCurveTo(cpx, cpy, x, y) {
      this._ensure(5);
      this._pushU32(17);
      this._pushF32(cpx); this._pushF32(cpy);
      this._pushF32(x); this._pushF32(y);
    }

    cubicTo(cp1x, cp1y, cp2x, cp2y, x, y) {
      this.bezierCurveTo(cp1x, cp1y, cp2x, cp2y, x, y);
    }

    bezierCurveTo(cp1x, cp1y, cp2x, cp2y, x, y) {
      this._ensure(7);
      this._pushU32(18);
      this._pushF32(cp1x); this._pushF32(cp1y);
      this._pushF32(cp2x); this._pushF32(cp2y);
      this._pushF32(x); this._pushF32(y);
    }

    arc(cx, cy, radius, startAngle, endAngle, ccw) {
      this.ellipse(cx, cy, radius, radius, 0, startAngle, endAngle, ccw);
    }

    arcTo(x1, y1, x2, y2, _radius) {
      this.quadraticCurveTo(x1, y1, x2, y2);
    }

    ellipse(cx, cy, rx, ry, rotation, startAngle, endAngle, ccw) {
      const rot = rotation || 0;
      const a0 = startAngle !== undefined ? startAngle : 0;
      let a1 = endAngle !== undefined ? endAngle : Math.PI * 2;
      if (ccw && a1 > a0) a1 -= Math.PI * 2;
      const sweep = a1 - a0;
      const steps = Math.max(8, Math.min(96, Math.ceil(Math.abs(sweep) * 12)));
      const cr = Math.cos(rot), sr = Math.sin(rot);
      for (let i = 0; i <= steps; i++) {
        const a = a0 + (sweep * i) / steps;
        const lx = Math.cos(a) * rx;
        const ly = Math.sin(a) * ry;
        const px = cx + lx * cr - ly * sr;
        const py = cy + lx * sr + ly * cr;
        if (i === 0 && !this._inPath) {
          this.moveTo(px, py);
        } else if (i === 0) {
          this.lineTo(px, py);
        } else {
          this.lineTo(px, py);
        }
      }
    }

    closePath() {
      this._ensure(1);
      this._pushU32(19);
    }

    fill(_fillRule) {
      this._ensure(5);
      this._pushU32(20);
      this._pushColor(this.fillStyle);
    }

    stroke() {
      this._ensure(7);
      this._pushU32(21);
      this._pushF32(this.lineWidth);
      this._pushF32(this.featherPx);
      this._pushColor(this.strokeStyle);
    }

    clip(_fillRule) {
      // Clipping is tracked via state save/restore; reserved for future GPU stencil clip pass.
    }

    fillText(text, x, y, maxWidth) {
      this._pushText(text, x, y, maxWidth, false);
    }

    strokeText(text, x, y, maxWidth) {
      this._pushText(text, x, y, maxWidth, true);
    }

    _pushText(text, x, y, maxWidth, strokeOnly) {
      const m = this._xform;
      const px = m[0] * x + m[2] * y + m[4];
      const py = m[1] * x + m[3] * y + m[5];
      const sizeMatch = /(\d+(?:\.\d+)?)px/i.exec(String(this.font || ""));
      const fontSize = sizeMatch ? parseFloat(sizeMatch[1]) : 24.0;
      const lowerFont = String(this.font || "").toLowerCase();
      const family = lowerFont.indexOf("mono") >= 0 ? "mono" : (lowerFont.indexOf("serif") >= 0 && lowerFont.indexOf("sans") < 0 ? "serif" : "sans");
      const rgba = parseColor(strokeOnly ? this.strokeStyle : this.fillStyle);
      this._texts.push({
        text: String(text),
        x: px,
        y: py,
        maxWidth: maxWidth !== undefined ? Number(maxWidth) : null,
        fontSize: fontSize,
        family: family,
        align: this.textAlign || "left",
        color: [rgba[0], rgba[1], rgba[2], rgba[3] * this.globalAlpha],
        strokeOnly: strokeOnly,
        blend: this._blendCode
      });
    }

    drawImage(src, dx, dy, dw, dh) {
      const m = this._xform;
      const px = m[0] * dx + m[2] * dy + m[4];
      const py = m[1] * dx + m[3] * dy + m[5];
      this._images.push({
        src: String(src),
        x: px,
        y: py,
        width: dw !== undefined ? Number(dw) : null,
        height: dh !== undefined ? Number(dh) : null,
        alpha: this.globalAlpha,
        blend: this._blendCode
      });
    }

    drawCrosshair(cx, cy, armLen, thickness, color) {
      this._ensure(9);
      this._pushU32(22);
      this._pushF32(cx); this._pushF32(cy);
      this._pushF32(armLen);
      this._pushF32(thickness !== undefined ? thickness : this.lineWidth);
      this._pushColor(color !== undefined ? color : this.strokeStyle);
    }

    drawBracketBox(x, y, w, h, arm, thickness, color) {
      this._ensure(11);
      this._pushU32(23);
      this._pushF32(x); this._pushF32(y); this._pushF32(w); this._pushF32(h);
      this._pushF32(arm !== undefined ? arm : 16);
      this._pushF32(thickness !== undefined ? thickness : this.lineWidth);
      this._pushColor(color !== undefined ? color : this.strokeStyle);
    }

    drawGrid(x, y, w, h, cols, rows, thickness, color) {
      this._ensure(12);
      this._pushU32(24);
      this._pushF32(x); this._pushF32(y); this._pushF32(w); this._pushF32(h);
      this._pushU32(cols | 0); this._pushU32(rows | 0);
      this._pushF32(thickness !== undefined ? thickness : 1.0);
      this._pushColor(color !== undefined ? color : this.strokeStyle);
    }

    _finish() {
      return {
        buffer: this._buf,
        byteLength: this._len * 4,
        texts: this._texts,
        images: this._images
      };
    }
  }

  g.__vmotion_createCanvasContext = function(width, height) {
    return new BinaryCanvasContext(width, height);
  };
})(globalThis);
