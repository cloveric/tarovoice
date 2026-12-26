// 珠, the glass ball of the app, drawn with WebGL 2. The shader is windows/crates/qingyu-app/src/pearl.wgsl and the way
// it moves is PearlMotion in Sources/QingYuApp/Pearl.swift: the ball here behaves as the one on the desktop does.
const VERTEX = `#version 300 es
void main() { gl_Position = vec4(vec2(float((gl_VertexID << 1) & 2), float(gl_VertexID & 2)) * vec2(2., -2.) + vec2(-1., 1.), 0., 1.); }`

const FRAGMENT = `#version 300 es
precision highp float;
precision highp int;
uniform vec2 res, hero;
uniform float heroR, time, flow, press, level, low, mid, slow, busy, done, px, variant, dark, floorOn, reach, glow;
uniform vec4 hist[45];
out vec4 colour;
#define saturate(x) clamp(x, 0., 1.)

float h21(vec2 p) { vec3 q = fract(p.xyx * .1031); q += dot(q, q.yzx + 33.33); return fract((q.x + q.y) * q.z); }
float at(int i) { return hist[i / 4][i % 4]; }
float past(float i0) { float i = clamp(i0, 0., 178.); int a = int(i); return mix(at(a), at(a + 1), fract(i)); }
float rbox(vec2 p, vec2 b, float r) { vec2 q = abs(p) - b + r; return min(max(q.x, q.y), 0.) + length(max(q, vec2(0.))) - r; }
float dith(vec2 p) { return (h21(p * 3.1) + h21(p * 3.1 + 7.7) - 1.) / 255.; }
float ign(vec2 p) { return fract(52.9829189 * fract(dot(p, vec2(.06711056, .00583715)))); }
float ss(float a, float b, float x) { float t = saturate((x - a) / (b - a)); return t * t * (3. - 2. * t); }

float pmap(vec3 q) {
    float b = busy, f = flow, idle = .10 + .05 * press;
    float d1 = (sin(q.x*1.7+f*1.1+q.z) + sin(q.y*1.5-f*.9+q.x*.7) + sin(q.z*1.8+f*1.3-q.y*.6)) * .2;
    float d2 = (sin(q.x*3.4+q.y*1.3-f*2.0) + sin(q.y*3.1+q.z*1.7+f*1.7) + sin(q.z*3.6-q.x*1.4+f*2.3)) * .13;
    float disp = d1 * (idle*.8 + low*.25) + d2 * (.01 + mid*.17);
    return length(q) - 1. + b * (.045 + .02*sin(time*4.2)) - disp * (1. - b*.6);
}
const vec3 PAL[40] = vec3[40](
    vec3(.16,.52,1.), vec3(.46,.34,1.), vec3(.93,.33,.78), vec3(1.,.42,.40), vec3(1.,.76,.36),
    vec3(.01,.16,.55), vec3(.02,.34,.88), vec3(.04,.58,.95), vec3(.22,.82,.90), vec3(.78,.98,.92),
    vec3(.0,.28,.27), vec3(.0,.47,.38), vec3(.10,.66,.45), vec3(.50,.84,.45), vec3(.98,.93,.62),
    vec3(.92,.22,.42), vec3(.99,.38,.42), vec3(1.,.55,.44), vec3(1.,.74,.54), vec3(1.,.92,.78),
    vec3(.14,.10,.55), vec3(.30,.16,.86), vec3(.50,.26,.98), vec3(.74,.38,.96), vec3(.98,.66,.92),
    vec3(.62,.19,.05), vec3(.90,.36,.06), vec3(1.,.57,.11), vec3(1.,.78,.30), vec3(1.,.94,.70),
    vec3(.47,.59,.84), vec3(.64,.74,.93), vec3(.82,.84,.95), vec3(.95,.85,.86), vec3(.99,.92,.85),
    vec3(.04,.05,.08), vec3(.11,.13,.19), vec3(.24,.28,.38), vec3(.46,.47,.57), vec3(.88,.80,.72));
vec3 silkCol(float h0) {
    int k = clamp(int(variant + .5), 0, 7) * 5; float h = saturate(h0) * 4.; int i = min(int(h), 3);
    return mix(PAL[k + i], PAL[k + i + 1], ss(0., 1., h - float(i)));
}
float awake() { return saturate(press + busy); }
float wander(float t) { return 1.7 * awake() * sin(t * .38); }
vec4 silk(vec3 p, float t) {
    vec3 w = p*1.55 + vec3(.3, -t*.10, t*.13); float a = .72 + .18*low;
    w += a * sin(w.yzx*1.25 + vec3(t*.52, -t*.43, t*.37)); w += a*.58 * sin(w.zxy*1.9 + vec3(-t*.41, t*.61, t*.33)); w += a*.30 * sin(w.yzx*3.1 + vec3(t*.7, t*.5, -t*.8));
    float g = dot(sin(w), cos(w.zxy)), e = .13 + .05*slow;
    float g2 = dot(sin(w*.72 + 1.7), cos(w.yzx*.72)), v = exp(-g*g/(e*e)) + .60*exp(-g2*g2/(e*e*1.7)) + .10;
    vec3 h = mix(p*1.55 + vec3(.3, 0., 0.), w + vec3(0., t*.10, -t*.13), awake()); float way = wander(t);
    return vec4(silkCol(.5 + .40*sin(p.y*1.5 - p.x*1.25 + h.z*.55 + 1.5 + way) + .20*sin(h.x*.9 + 2.2 + way*.6) + .10*(slow - .3)), v);
}
float softbox(vec3 r, vec3 d, vec2 b, float rr, float s) {
    vec3 kr = normalize(cross(vec3(0., 1., 0.), d)), ku = cross(d, kr); float f = dot(r, d); vec2 w = vec2(dot(r, kr), dot(r, ku)) / max(f, .2);
    return ss(s, -s, rbox(w, b, rr)) * step(0., f);
}

void main() {
    vec2 here = vec2(gl_FragCoord.x, res.y*px - gl_FragCoord.y), ip = here / px;
    vec2 d = ip - hero; float R = heroR; vec2 q2 = vec2(d.x, -d.y) / R;
    vec4 o = vec4(0.); float t = flow*1.15 + 4., live = floorOn;
    if (live > .01) {
        vec2 g = ip - (hero + vec2(0., R*1.24)); g.y /= .27; float G = length(g) + .01, k = (G - R*.35) / (2.1*reach), e = 1.5;
        float slope = past(k - e) - past(k + e);
        float f = ss(0., 26., G - R*.35) * exp(-max(G - R, 0.) / (88.*reach)) * ss(res.y, res.y - 18., ip.y) * ss(0., 40., min(ip.x, res.x - ip.x)) * live * ss(.9, .0, busy);
        float lit = slope * (g.y/G*.8 - g.x/G*.35) * f * 1.5;
        if (lit > 0.) o = vec4(1.) * min(lit * mix(1., .20, dark), .95); else o = vec4(vec3(.40, .34, .54) * mix(.75, 0., dark), 1.) * min(-lit*.5, .5);
    }
    {
        vec2 s = (ip - (hero + vec2(R*.04, R*1.25))) / vec2(R*.98, R*.15); float a = exp(-dot(s, s)*1.4) * mix(.26, .55, dark) * (1. - .4*busy);
        o = vec4(vec3(.34, .27, .52) * (1. - dark) * a, a) + o * (1. - a);
        vec2 c0 = ip - (hero + vec2(0., R*1.25)); float br = (.62 + .75*level + .25*press) * (1. - .55*busy);
        for (int j = 0; j < 3; j++) {
            float n = float(j), x = (n - 1.)*.40 + .10*sin(t*.5 + n*2.1); vec2 z = (c0 - vec2(x*R, R*.015*(n - 1.))) / vec2(R*.46, R*.095);
            vec3 k = mix(silkCol(.12 + .38*n + .12*sin(1.4 + n + wander(t))), vec3(1.), .30); float w = min(exp(-dot(z, z)*1.35)*br*.62, .9); o = vec4(k*w, w) + o*(1. - w);
        }
        vec2 z = (c0 - vec2(R*.03*sin(t*.4), 0.)) / vec2(R*.30, R*.045); float w = min(exp(-dot(z, z)*1.5)*br, .95); o = vec4(vec3(1., .97, .93)*w, w) + o*(1. - w);
    }
    if (glow > .004) {
        float r = max(length(q2), .001), way = max(r - 1., 0.); vec2 brim = min(ip, res - ip);
        float w = glow*(.24*exp(-way/.10) + .11*exp(-way/.26))*ss(0., R*.45, min(brim.x, brim.y));
        if (w > .003) {
            vec2 side = q2/r; vec3 k = vec3(0.);
            for (int j = -2; j <= 2; j++) { float s = sin(float(j)*.42), z = cos(float(j)*.42); k += silk(vec3(side.x*z - side.y*s, side.x*s + side.y*z, .35)*.80, t).xyz*.2; }
            k = mix(k/max(.35, max(k.r, max(k.g, k.b))), vec3(1.), mix(.06, .12, dark));
            w = min(w, .72); float cover = w*mix(1., .55, dark); o = vec4(k*w, cover) + o*(1. - cover);
        }
    }
    float edge = 1.5 / (R*px*.33);
    if (length(q2) < 1.31 + edge) {
        float tz = 2.2, md = 9.; bool hit = false; vec3 q = vec3(q2, 0.);
        for (int k = 0; k < 56; k++) { q = vec3(q2, tz); float m = pmap(q); md = min(md, m); if (m < .002) { hit = true; break; } tz -= m*.72; if (tz < -2.2) break; }
        float a = ss(edge, 0., md); if (hit) a = 1.;
        if (a > .003) {
            vec2 e = vec2(.012, 0.);
            vec3 n = normalize(vec3(pmap(q + e.xyy) - pmap(q - e.xyy), pmap(q + e.yxy) - pmap(q - e.yxy), pmap(q + e.yyx) - pmap(q - e.yyx)));
            if (!hit) n = normalize(vec3(q2, .05));
            float nz = saturate(n.z), fr = .03 + .97*pow(1. - nz, 4.2);
            vec3 l = q, one = vec3(1.);
            float moon = step(5.5, variant) * step(variant, 6.5);
            vec3 rd = refract(vec3(0., 0., -1.), n, 1./1.36);
            vec3 ex = l + rd*max(.05, -2.*dot(l, rd)), k0 = silkCol(.06), k1 = silkCol(.32), k3 = silkCol(.78); float dkg = ss(6.5, 7., variant);
            vec3 bg = mix(mix(mix(one, k3, .13), mix(one, k1, .12), saturate(.5 - ex.x*.7)), mix(one, k0, .30), ss(-.85, .70, ex.y));
            bg = mix(bg, vec3(.42, .44, .52), dkg*.75); bg *= mix(1., .90, moon) * mix(1., .62, dark);
            float len = max(.10, -2.*dot(l, rd)*mix(1., .45, busy)), ds = len/26., s = ds*(.35 + .5*ign(here)); vec3 acc = vec3(0.), more = vec3(0.); float T = 1.;
            for (int k = 0; k < 26; k++) {
                vec3 p = q + rd*s; float inside = ss(0., -.20, pmap(p)); vec4 sk = silk(p, t); float v = sk.w*inside;
                float lit = .80 + .34*ss(-.9, .8, p.y*.5 + p.z*.5 - p.x*.3) - .10*moon, al = 1. - exp(-v*ds*(3.1 + 1.6*slow + 2.6*busy));
                acc += T*al*(sk.xyz*lit + one*pow(v*.62, 6.)*.10); more += T*al*sk.xyz; T *= 1. - al; s += ds;
            }
            vec3 c = acc + T*bg;
            vec3 md2 = l + rd*(-dot(l, rd)), own = mix(c/max(.001, max(c.r, max(c.g, c.b))), vec3(1., .95, .90), .15);
            float r2 = dot(md2, md2), room = ss(.75, .30, min(c.r, min(c.g, c.b))), came = 0.; if (done < 1.) came = exp(-done*5.);
            float base = .06 + .08*press + .12*busy, m = mix(1., .30, moon), said = min(level, .60);
            c += more*said*mix(mix(.14, -.08, moon)*mix(1., .2, dkg), mix(.50, .14, moon), room);
            c += mix(own*(exp(-r2*(4.6 - .6*level))*(base + .24*level)*m*mix(1., .30, dkg) + .07*came*m), vec3(1., .93, .88)*(exp(-r2*(4.6 - 2.2*said))*(base + .70*said + .18*glow)*m + .18*came), room);
            c += more*glow*mix(.17, .045, moon)*mix(1., .45, dkg);
            vec3 L = normalize(vec3(-.52, .70, .50)); float gather = pow(saturate(dot(normalize(ex), -L)), 3.2);
            c += mix(vec3(1., .86, .80), vec3(.80, .90, 1.), saturate(.5 + l.x*.6))*gather*.30;
            float wall = ss(.62, .05, nz); c = mix(c, c*mix(mix(vec3(.62), k1, .55), mix(one, k3, .55), ss(-.7, .8, l.x - l.y*.6)), wall*.62);
            vec3 r = reflect(vec3(0., 0., -1.), normalize(mix(n, normalize(l + vec3(0., 0., .05)), .55)));
            float sky = ss(-.3, .9, r.y); c = mix(c, mix(vec3(.86, .84, .95), one, sky), fr*.78);
            float win = softbox(r, normalize(vec3(-.60, .62, .52)), vec2(.42, .30), .13, .035) * (.55 + .45*ss(-.5, .6, r.y));
            float strip = softbox(r, normalize(vec3(.88, -.30, .36)), vec2(.10, .50), .09, .05);
            c += win*.80 + strip*.34*vec3(1., .95, .98) + .9*pow(saturate(dot(r, normalize(vec3(-.10, .86, .50)))), 420.);
            c += ss(.20, .06, nz)*ss(.0, .05, nz)*.42*(.35 + .65*ss(.2, -.8, l.y));
            c = c/(1. + max(0., max(c.r, max(c.g, c.b)) - 1.)*.75); c = clamp(c, vec3(0.), one);
            o = vec4(c*a, a) + o*(1. - a);
        }
    }
    colour = vec4(o.rgb + dith(ip)*o.a, o.a);
}`

export const PEARLS = ['dawn', 'sea', 'jade', 'peach', 'violet', 'amber', 'moon', 'smoke']

const spring = (response, damping) => ({ x: 0, v: 0, to: 0, w: 2 * Math.PI / response, z: damping })
function settle(s, dt) {
    const h = dt / 4
    for (let i = 0; i < 4; i++) { s.v += (-s.w * s.w * (s.x - s.to) - 2 * s.z * s.w * s.v) * h; s.x += s.v * h }
}

/** A voice for demonstrations. */
export function voiceAt(t) {
    const syllable = Math.pow(Math.abs(Math.sin(t * 7.3 + .6 * Math.sin(t * 2.1))), .8)
    return Math.min(1, Math.max(0, syllable * (.62 + .38 * Math.sin(t * 1.7 + .4)) * .95))
}

class Motion {
    u = { time: 0, flow: 0, press: 0, level: 0, low: 0, mid: 0, slow: 0, busy: 0, done: 1, glow: 0 }
    history = new Float32Array(180)
    voice = 'quiet'
    #clock = 0
    #press = spring(.42, .62)
    #busy = spring(.5, .95)
    #level = spring(.16, .8)

    set(voice) {
        if (this.voice === 'working' && voice === 'quiet') this.u.done = 0
        this.voice = voice
        this.#press.to = voice === 'listening' ? 1 : 0
        this.#busy.to = voice === 'working' ? 1 : 0
    }

    step(dt, loudness) {
        const u = this.u
        u.time += dt
        this.#level.to = this.voice === 'listening' ? loudness : 0
        settle(this.#level, dt)
        u.level = Math.max(0, this.#level.x)
        const sudden = Math.max(0, u.level - u.low)
        u.low += (.92 * u.level - u.low) * (1 - Math.exp(-dt * 9))
        u.mid += (Math.min(1, .36 * u.level + 1.2 * sudden) - u.mid) * (1 - Math.exp(-dt * 16))
        const loud = Math.min(1, u.level * 1.5)
        u.slow += (loud - u.slow) * (1 - Math.exp(-dt * (loud > u.slow ? 3 : .9)))
        this.#clock += dt * 60
        while (this.#clock >= 1) { this.#clock -= 1; this.history.copyWithin(1, 0); this.history[0] = u.level }
        settle(this.#press, dt)
        settle(this.#busy, dt)
        u.press = this.#press.x
        u.busy = Math.min(Math.max(this.#busy.x, 0), 1.05)
        u.flow += dt * (.22 + .25 * Math.max(0, u.press) + u.level * 1.5 + u.busy * .8)
        if (u.done < 1) u.done = Math.min(1, u.done + dt / 1.25)
        u.glow = .16 * Math.min(Math.max(0, u.press), 1.1) + .92 * Math.min(1, Math.pow(u.level * 1.35, .75)) + .34 * u.busy + (u.done < 1 ? .35 * Math.exp(-u.done * 4) : 0)
    }
}

/** Draws one ball on a canvas, only while the canvas can be seen. `place` says where it lies: { x, y, r } in CSS pixels. */
export class Pearl {
    motion = new Motion()
    loudness = () => 0
    onStep = () => {}

    static on(canvas, place) {
        const gl = canvas.getContext('webgl2', { premultipliedAlpha: true, antialias: false, powerPreference: 'low-power', failIfMajorPerformanceCaveat: true })
        return gl ? new Pearl(canvas, gl, place) : null
    }

    constructor(canvas, gl, place) {
        Object.assign(this, { canvas, gl, place, variant: 0, dark: false, still: false, seen: false, frame: 0, last: 0, quality: 1, late: 0 })
        this.#prepare()
        canvas.addEventListener('webglcontextlost', event => { event.preventDefault(); this.at = null; canvas.classList.remove('ready') })
        canvas.addEventListener('webglcontextrestored', () => { this.#prepare(); this.#size(); this.draw(); this.#go() })
        new ResizeObserver(() => { this.#size(); this.draw() }).observe(canvas)
        new IntersectionObserver(([entry]) => { this.seen = entry.isIntersecting; this.#go() }).observe(canvas)
        document.addEventListener('visibilitychange', () => this.#go())
        for (let i = 0; i < 240; i++) this.motion.step(1 / 60, 0)
        this.#size()
        this.draw()
    }

    #prepare() {
        const gl = this.gl, program = gl.createProgram()
        for (const [kind, source] of [[gl.VERTEX_SHADER, VERTEX], [gl.FRAGMENT_SHADER, FRAGMENT]]) {
            const shader = gl.createShader(kind)
            gl.shaderSource(shader, source)
            gl.compileShader(shader)
            gl.attachShader(program, shader)
        }
        gl.linkProgram(program)
        if (!gl.getProgramParameter(program, gl.LINK_STATUS)) return console.warn(gl.getProgramInfoLog(program))
        gl.useProgram(program)
        gl.bindVertexArray(gl.createVertexArray())
        this.at = new Proxy({}, { get: (known, name) => known[name] ??= gl.getUniformLocation(program, name) })
    }

    #size() {
        const { clientWidth: w, clientHeight: h } = this.canvas
        this.scale = Math.min(devicePixelRatio || 1, 2, Math.sqrt(2.6e6 / Math.max(1, w * h))) * this.quality
        this.canvas.width = Math.max(1, Math.round(w * this.scale))
        this.canvas.height = Math.max(1, Math.round(h * this.scale))
    }

    look(variant, dark) { this.variant = variant; this.dark = dark; this.draw() }

    draw() {
        const { gl, at, canvas, scale, motion } = this, u = motion.u
        if (!at || canvas.width < 2) return
        const { x, y, r } = this.place()
        gl.viewport(0, 0, canvas.width, canvas.height)
        gl.uniform2f(at.res, canvas.width / scale, canvas.height / scale)
        gl.uniform2f(at.hero, x, y)
        gl.uniform1f(at.heroR, r * (1 + .10 * u.press + .09 * u.level))
        for (const name in u) gl.uniform1f(at[name], u[name])
        gl.uniform1f(at.px, scale)
        gl.uniform1f(at.variant, this.variant)
        gl.uniform1f(at.dark, this.dark ? 1 : 0)
        gl.uniform1f(at.floorOn, 1)
        gl.uniform1f(at.reach, r / 62)
        gl.uniform4fv(at.hist, motion.history)
        gl.drawArrays(gl.TRIANGLES, 0, 3)
        canvas.classList.add('ready')
    }

    #go() {
        const run = this.seen && !this.still && !document.hidden
        if (run && !this.frame) { this.last = 0; this.frame = requestAnimationFrame(now => this.#tick(now)) }
        if (!run && this.frame) { cancelAnimationFrame(this.frame); this.frame = 0 }
    }

    #tick(now) {
        this.frame = requestAnimationFrame(next => this.#tick(next))
        const quiet = this.motion.voice === 'quiet' && this.motion.u.done >= 1 && this.motion.u.slow < .02
        // At rest it hardly moves, so half the pictures are enough.
        if (this.last && quiet && now - this.last < 30) return
        // Fewer pixels where the graphics cannot keep up.
        this.late = this.last && now - this.last > (quiet ? 50 : 26) ? this.late + 1 : Math.max(0, this.late - .5)
        if (this.late > 20 && this.quality > .4) { this.quality *= .75; this.late = 0; this.#size() }
        const dt = Math.min(.05, this.last ? (now - this.last) / 1000 : 1 / 60)
        this.last = now
        this.onStep(dt)
        for (let left = dt; left > 1e-4; left -= 1 / 60) this.motion.step(Math.min(left, 1 / 60), this.loudness())
        this.draw()
    }

    wake() { this.#go() }
}
