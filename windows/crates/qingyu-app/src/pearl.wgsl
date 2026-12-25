// 珠, the glass ball. The same as Sources/QingYuApp/Resources/pearl-shader.txt on the Mac: change both.
// Lengths are points of the view, origin top left. `corner` is where the view begins in the window, in pixels.
struct Stage {
    res: vec2f, hero: vec2f,
    heroR: f32, time: f32, flow: f32, press: f32,
    level: f32, low: f32, mid: f32, slow: f32,
    busy: f32, done: f32, px: f32, variant: f32,
    dark: f32, floorOn: f32, reach: f32, glow: f32,       // glow: how much it shines, 0 at rest
    corner: vec2f, spare: vec2f,
    hist: array<vec4f, 45>,
};
@group(0) @binding(0) var<uniform> u: Stage;

fn h21(p: vec2f) -> f32 { var q = fract(vec3f(p.xyx) * .1031); q += dot(q, q.yzx + 33.33); return fract((q.x + q.y) * q.z); }
fn at(i: i32) -> f32 { return u.hist[i / 4][i % 4]; }
// loudness, i sixtieths of a second ago
fn past(i0: f32) -> f32 { let i = clamp(i0, 0., 178.); let a = i32(i); return mix(at(a), at(a + 1), fract(i)); }
fn rbox(p: vec2f, b: vec2f, r: f32) -> f32 { let q = abs(p) - b + r; return min(max(q.x, q.y), 0.) + length(max(q, vec2f(0.))) - r; }
fn dith(p: vec2f) -> f32 { return (h21(p * 3.1) + h21(p * 3.1 + 7.7) - 1.) / 255.; }
fn ign(p: vec2f) -> f32 { return fract(52.9829189 * fract(dot(p, vec2f(.06711056, .00583715)))); }
// smoothstep with the ends the other way round is not defined everywhere
fn ss(a: f32, b: f32, x: f32) -> f32 { let t = saturate((x - a) / (b - a)); return t * t * (3. - 2. * t); }

@vertex fn quad(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
    return vec4f(vec2f(f32((i << 1u) & 2u), f32(i & 2u)) * vec2f(2., -2.) + vec2f(-1., 1.), 0., 1.);
}

fn pmap(q: vec3f) -> f32 {
    let b = u.busy; let f = u.flow; let idle = .10 + .05 * u.press;
    let d1 = (sin(q.x*1.7+f*1.1+q.z) + sin(q.y*1.5-f*.9+q.x*.7) + sin(q.z*1.8+f*1.3-q.y*.6)) * .2;
    let d2 = (sin(q.x*3.4+q.y*1.3-f*2.0) + sin(q.y*3.1+q.z*1.7+f*1.7) + sin(q.z*3.6-q.x*1.4+f*2.3)) * .13;
    let disp = d1 * (idle*.8 + u.low*.25) + d2 * (.01 + u.mid*.17);
    return length(q) - 1. + b * (.045 + .02*sin(u.time*4.2)) - disp * (1. - b*.6);
}

var<private> PAL: array<vec3f, 40> = array<vec3f, 40>(
    vec3f(.16,.52,1.), vec3f(.46,.34,1.), vec3f(.93,.33,.78), vec3f(1.,.42,.40), vec3f(1.,.76,.36),
    vec3f(.01,.16,.55), vec3f(.02,.34,.88), vec3f(.04,.58,.95), vec3f(.22,.82,.90), vec3f(.78,.98,.92),
    vec3f(.0,.28,.27), vec3f(.0,.47,.38), vec3f(.10,.66,.45), vec3f(.50,.84,.45), vec3f(.98,.93,.62),
    vec3f(.92,.22,.42), vec3f(.99,.38,.42), vec3f(1.,.55,.44), vec3f(1.,.74,.54), vec3f(1.,.92,.78),
    vec3f(.14,.10,.55), vec3f(.30,.16,.86), vec3f(.50,.26,.98), vec3f(.74,.38,.96), vec3f(.98,.66,.92),
    vec3f(.62,.19,.05), vec3f(.90,.36,.06), vec3f(1.,.57,.11), vec3f(1.,.78,.30), vec3f(1.,.94,.70),
    vec3f(.47,.59,.84), vec3f(.64,.74,.93), vec3f(.82,.84,.95), vec3f(.95,.85,.86), vec3f(.99,.92,.85),
    vec3f(.04,.05,.08), vec3f(.11,.13,.19), vec3f(.24,.28,.38), vec3f(.46,.47,.57), vec3f(.88,.80,.72));
fn silkCol(h0: f32) -> vec3f {
    let k = clamp(i32(u.variant + .5), 0, 7) * 5; let h = saturate(h0) * 4.; let i = min(i32(h), 3);
    return mix(PAL[k + i], PAL[k + i + 1], ss(0., 1., h - f32(i)));
}
// how far the colours have wandered: they do so while somebody speaks, and come back to rest where the settings show them
fn awake() -> f32 { return saturate(u.press + u.busy); }
fn wander(t: f32) -> f32 { return 1.7 * awake() * sin(t * .38); }
// folded sheets of coloured light: the colour, and in w how much veil there is at p
fn silk(p: vec3f, t: f32) -> vec4f {
    var w = p*1.55 + vec3f(.3, -t*.10, t*.13); let a = .72 + .18*u.low;
    w += a * sin(w.yzx*1.25 + vec3f(t*.52, -t*.43, t*.37)); w += a*.58 * sin(w.zxy*1.9 + vec3f(-t*.41, t*.61, t*.33)); w += a*.30 * sin(w.yzx*3.1 + vec3f(t*.7, t*.5, -t*.8));
    let g = dot(sin(w), cos(w.zxy)); let e = .13 + .05*u.slow;
    let g2 = dot(sin(w*.72 + 1.7), cos(w.yzx*.72)); let v = exp(-g*g/(e*e)) + .60*exp(-g2*g2/(e*e*1.7)) + .10;
    let h = mix(p*1.55 + vec3f(.3, 0., 0.), w + vec3f(0., t*.10, -t*.13), awake()); let way = wander(t);
    return vec4f(silkCol(.5 + .40*sin(p.y*1.5 - p.x*1.25 + h.z*.55 + 1.5 + way) + .20*sin(h.x*.9 + 2.2 + way*.6) + .10*(u.slow - .3)), v);
}
fn softbox(r: vec3f, d: vec3f, b: vec2f, rr: f32, s: f32) -> f32 {
    let kr = normalize(cross(vec3f(0., 1., 0.), d)); let ku = cross(d, kr); let f = dot(r, d); let w = vec2f(dot(r, kr), dot(r, ku)) / max(f, .2);
    return ss(s, -s, rbox(w, b, rr)) * step(0., f);
}

@fragment fn pearl(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    let here = pos.xy - u.corner; let ip = here / u.px;
    let d = ip - u.hero; let R = u.heroR; let q2 = vec2f(d.x, -d.y) / R;
    var o = vec4f(0.); let t = u.flow*1.15 + 4.; let live = u.floorOn;
    // the ground under it behaves like milk: every syllable runs outward as a low wave, seen in perspective
    if (live > .01) {
        var g = ip - (u.hero + vec2f(0., R*1.24)); g.y /= .27; let G = length(g) + .01; let k = (G - R*.35) / (2.1*u.reach); let e = 1.5;
        let slope = past(k - e) - past(k + e);
        let f = ss(0., 26., G - R*.35) * exp(-max(G - R, 0.) / (88.*u.reach)) * ss(u.res.y, u.res.y - 18., ip.y) * ss(0., 40., min(ip.x, u.res.x - ip.x)) * live * ss(.9, .0, u.busy);
        let lit = slope * (g.y/G*.8 - g.x/G*.35) * f * 1.5;
        if (lit > 0.) { o = vec4f(1.) * min(lit * mix(1., .20, u.dark), .95); } else { o = vec4f(vec3f(.40, .34, .54) * mix(.75, 0., u.dark), 1.) * min(-lit*.5, .5); }
    }
    // soft shadow, and the coloured light that the glass gathers on the ground
    {
        let s = (ip - (u.hero + vec2f(R*.04, R*1.25))) / vec2f(R*.98, R*.15); let a = exp(-dot(s, s)*1.4) * mix(.26, .55, u.dark) * (1. - .4*u.busy);
        o = vec4f(vec3f(.34, .27, .52) * (1. - u.dark) * a, a) + o * (1. - a);
        let c0 = ip - (u.hero + vec2f(0., R*1.25)); let br = (.62 + .75*u.level + .25*u.press) * (1. - .55*u.busy);
        for (var j = 0; j < 3; j++) {
            let n = f32(j); let x = (n - 1.)*.40 + .10*sin(t*.5 + n*2.1); let z = (c0 - vec2f(x*R, R*.015*(n - 1.))) / vec2f(R*.46, R*.095);
            let k = mix(silkCol(.12 + .38*n + .12*sin(1.4 + n + wander(t))), vec3f(1.), .30); let w = min(exp(-dot(z, z)*1.35)*br*.62, .9); o = vec4f(k*w, w) + o*(1. - w);
        }
        let z = (c0 - vec2f(R*.03*sin(t*.4), 0.)) / vec2f(R*.30, R*.045); let w = min(exp(-dot(z, z)*1.5)*br, .95); o = vec4f(vec3f(1., .97, .93)*w, w) + o*(1. - w);
    }
    // its glow: the silk behind that side of the glass, blurred into the air close around it
    if (u.glow > .004) {
        let r = max(length(q2), .001); let way = max(r - 1., 0.); let brim = min(ip, u.res - ip);
        var w = u.glow*(.24*exp(-way/.10) + .11*exp(-way/.26))*ss(0., R*.45, min(brim.x, brim.y));
        if (w > .003) {
            let side = q2/r; var k = vec3f(0.);
            for (var j = -2; j <= 2; j++) { let s = sin(f32(j)*.42); let z = cos(f32(j)*.42); k += silk(vec3f(side.x*z - side.y*s, side.x*s + side.y*z, .35)*.80, t).xyz*.2; }
            k = mix(k/max(.35, max(k.r, max(k.g, k.b))), vec3f(1.), mix(.06, .12, u.dark));
            w = min(w, .72); let cover = w*mix(1., .55, u.dark); o = vec4f(k*w, cover) + o*(1. - cover);
        }
    }
    // half the width of the soft rim. The surface never swells beyond 1.30.
    let edge = 1.5 / (R*u.px*.33);
    if (length(q2) < 1.31 + edge) {
        var tz = 2.2; var md = 9.; var hit = false; var q = vec3f(q2, 0.);
        for (var k = 0; k < 56; k++) { q = vec3f(q2, tz); let m = pmap(q); md = min(md, m); if (m < .002) { hit = true; break; } tz -= m*.72; if (tz < -2.2) { break; } }
        var a = ss(edge, 0., md); if (hit) { a = 1.; }
        if (a > .003) {
            let e = vec2f(.012, 0.);
            var n = normalize(vec3f(pmap(q + e.xyy) - pmap(q - e.xyy), pmap(q + e.yxy) - pmap(q - e.yxy), pmap(q + e.yyx) - pmap(q - e.yyx)));
            if (!hit) { n = normalize(vec3f(q2, .05)); }
            let nz = saturate(n.z); let fr = .03 + .97*pow(1. - nz, 4.2);
            let l = q; let one = vec3f(1.);
            let moon = step(5.5, u.variant) * step(u.variant, 6.5);   // the pale ball keeps its shape only if the voice adds less light
            let rd = refract(vec3f(0., 0., -1.), n, 1./1.36);
            // what shines through the ball: a bright ground low down, cooler above
            let ex = l + rd*max(.05, -2.*dot(l, rd)); let k0 = silkCol(.06); let k1 = silkCol(.32); let k3 = silkCol(.78); let dkg = ss(6.5, 7., u.variant);
            var bg = mix(mix(mix(one, k3, .13), mix(one, k1, .12), saturate(.5 - ex.x*.7)), mix(one, k0, .30), ss(-.85, .70, ex.y));
            bg = mix(bg, vec3f(.42, .44, .52), dkg*.75); bg *= mix(1., .90, moon) * mix(1., .62, u.dark);
            // walk through the silk
            let len = max(.10, -2.*dot(l, rd)*mix(1., .45, u.busy)); let ds = len/26.; var s = ds*(.35 + .5*ign(pos.xy - u.corner)); var acc = vec3f(0.); var more = vec3f(0.); var T = 1.;
            for (var k = 0; k < 26; k++) {
                let p = q + rd*s; let inside = ss(0., -.20, pmap(p)); let sk = silk(p, t); let v = sk.w*inside;
                let lit = .80 + .34*ss(-.9, .8, p.y*.5 + p.z*.5 - p.x*.3) - .10*moon; let al = 1. - exp(-v*ds*(3.1 + 1.6*u.slow + 2.6*u.busy));
                acc += T*al*(sk.xyz*lit + one*pow(v*.62, 6.)*.10); more += T*al*sk.xyz; T *= 1. - al; s += ds;
            }
            var c = acc + T*bg;
            // a heart of light that answers the voice. Where the silk is pale already it takes the colour of the silk and is weaker
            let mid = l + rd*(-dot(l, rd)); let own = mix(c/max(.001, max(c.r, max(c.g, c.b))), vec3f(1., .95, .90), .15);
            let r2 = dot(mid, mid); let room = ss(.75, .30, min(c.r, min(c.g, c.b))); var came = 0.; if (u.done < 1.) { came = exp(-u.done*5.); }
            let base = .06 + .08*u.press + .12*u.busy; let m = mix(1., .30, moon); let said = min(u.level, .60);
            c += more*said*mix(mix(.14, -.08, moon)*mix(1., .2, dkg), mix(.50, .14, moon), room);
            c += mix(own*(exp(-r2*(4.6 - .6*u.level))*(base + .24*u.level)*m*mix(1., .30, dkg) + .07*came*m), vec3f(1., .93, .88)*(exp(-r2*(4.6 - 2.2*said))*(base + .70*said + .18*u.glow)*m + .18*came), room);
            c += more*u.glow*mix(.17, .045, moon)*mix(1., .45, dkg);
            // glass: light gathers opposite the lamp, the wall darkens and takes colour toward the edge
            let L = normalize(vec3f(-.52, .70, .50)); let gather = pow(saturate(dot(normalize(ex), -L)), 3.2);
            c += mix(vec3f(1., .86, .80), vec3f(.80, .90, 1.), saturate(.5 + l.x*.6))*gather*.30;
            let wall = ss(.62, .05, nz); c = mix(c, c*mix(mix(vec3f(.62), k1, .55), mix(one, k3, .55), ss(-.7, .8, l.x - l.y*.6)), wall*.62);
            let r = reflect(vec3f(0., 0., -1.), normalize(mix(n, normalize(l + vec3f(0., 0., .05)), .55)));
            let sky = ss(-.3, .9, r.y); c = mix(c, mix(vec3f(.86, .84, .95), one, sky), fr*.78);
            let win = softbox(r, normalize(vec3f(-.60, .62, .52)), vec2f(.42, .30), .13, .035) * (.55 + .45*ss(-.5, .6, r.y));
            let strip = softbox(r, normalize(vec3f(.88, -.30, .36)), vec2f(.10, .50), .09, .05);
            c += win*.80 + strip*.34*vec3f(1., .95, .98) + .9*pow(saturate(dot(r, normalize(vec3f(-.10, .86, .50)))), 420.);
            c += ss(.20, .06, nz)*ss(.0, .05, nz)*.42*(.35 + .65*ss(.2, -.8, l.y));       // thin bright lip
            c = c/(1. + max(0., max(c.r, max(c.g, c.b)) - 1.)*.75); c = clamp(c, vec3f(0.), one);
            o = vec4f(c*a, a) + o*(1. - a);
        }
    }
    return vec4f(o.rgb + dith(ip)*o.a, o.a);
}
