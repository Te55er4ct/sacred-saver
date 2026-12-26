// The artwork. Runs once per pixel, 30 times a second.
// Brightness and scene length are set in ~/.config/sacred-saver.conf
precision highp float;
precision highp int;
uniform vec2  uSize;    // screen size in pixels
uniform float uTime;        // seconds since it appeared
uniform int   uScene;       // which scene, counting from 0
uniform float uSceneTime;   // seconds since this scene began
uniform float uSceneLength; // seconds per scene
uniform float uBright;      // brightness
out vec4 fragColor;

#define FADE 6.0        // seconds of fade in / fade out

// like smoothstep, but also well defined when the edges run backwards
float sstep(float a, float b, float x) { x = clamp((x - a)/(b - a), 0.0, 1.0); return x*x*(3.0 - 2.0*x); }

const float PI  = 3.14159265359;
const float TAU = 6.28318530718;
const float PHI = 1.61803398875;

vec2 rot(vec2 p, float a) { float c = cos(a), s = sin(a); return vec2(c*p.x - s*p.y, s*p.x + c*p.y); }
float hash(vec2 p) { return fract(sin(dot(p, vec2(127.1, 311.7))) * 43758.5453); }
float seg(vec2 p, vec2 a, vec2 b) {
    vec2 pa = p - a, ba = b - a;
    return length(pa - ba * clamp(dot(pa, ba) / dot(ba, ba), 0.0, 1.0));
}
// thin line with a soft halo
float glow(float d, float px) {
    return sstep(1.6*px, 0.0, d) * 0.75 + 0.0016 / (d + 0.007) * 0.55 * sstep(0.10, 0.0, d);
}
// muted gold -> teal -> violet
vec3 pal(float x) {
    vec3 a = vec3(0.85, 0.62, 0.28), b = vec3(0.16, 0.58, 0.62), c = vec3(0.44, 0.30, 0.78);
    x = fract(x) * 3.0;
    if (x < 1.0) return mix(a, b, sstep(0.0, 1.0, x));
    if (x < 2.0) return mix(b, c, sstep(0.0, 1.0, x - 1.0));
    return mix(c, a, sstep(0.0, 1.0, x - 2.0));
}

// 1. Flower of Life: circles on a hexagonal lattice, unfolding from the centre
vec3 flower(vec2 p, float t, float px) {
    p = rot(p, t * 0.012);
    float R = 0.17;
    float grow = sstep(0.0, 40.0, t) * 0.88;
    vec2 e1 = vec2(R, 0.0), e2 = vec2(0.5*R, 0.8660254*R);
    float v = p.y / e2.y, u = (p.x - v*e2.x) / R;
    vec2 base = floor(vec2(u, v));
    vec3 col = vec3(0.0);
    for (int j = -1; j <= 2; j++)
    for (int i = -1; i <= 2; i++) {
        vec2 g = base + vec2(float(i), float(j));
        vec2 c = g.x*e1 + g.y*e2;
        float l = length(c);
        float on = sstep(l - 0.02, l + 0.12, grow) * step(l, 0.70);
        float breathe = 0.65 + 0.35 * sin(t*0.25 - l*7.0);
        col += pal(l*0.6 + t*0.006) * glow(abs(length(p - c) - R), px) * on * breathe;
    }
    col += pal(0.05) * glow(abs(length(p) - 0.90), px) * sstep(30.0, 45.0, t) * 0.8;
    return col * 0.8;
}

// 2. Metatron's Cube: 13 circles, every centre joined to every other
vec2 node(int i) {
    if (i == 0) return vec2(0.0);
    float r = i < 7 ? 0.36 : 0.72;
    float a = float(i - 1) * PI / 3.0 + PI / 6.0;
    return r * vec2(cos(a), sin(a));
}
vec3 metatron(vec2 p, float t, float px) {
    p = rot(p, -t * 0.015);
    vec3 col = vec3(0.0);
    float k = 0.0;
    for (int i = 0; i < 13; i++) {
        vec2 a = node(i);
        col += pal(length(a)*0.5 + t*0.005) * glow(abs(length(p - a) - 0.18), px) * 0.7
             * sstep(float(i)*0.8, float(i)*0.8 + 5.0, t + 4.0);
        for (int j = i + 1; j < 13; j++) {
            float on = sstep(8.0 + k*0.35, 14.0 + k*0.35, t);
            float w = 0.30 + 0.22 * sin(t*0.3 + k*0.61);
            col += pal(0.33 + k*0.006 + t*0.005) * glow(seg(p, a, node(j)), px) * w * on;
            k += 1.0;
        }
    }
    return col * 0.75;
}

// 3. Golden-angle spiral (phi), the sunflower pattern
vec3 phyllo(vec2 p, float t, float px) {
    p = rot(p, t * 0.02);
    float c = 0.036, r = length(p), reach = 0.030;
    float ga = TAU * (1.0 - 1.0/PHI);
    int n0 = int(max(1.0, floor(pow(max(r - reach, 0.0)/c, 2.0))));
    int n1 = int(ceil(pow((r + reach)/c, 2.0)));
    n1 = min(n1, 620);
    float grow = sstep(0.0, 45.0, t) * 640.0;
    vec3 col = vec3(0.0);
    for (int n = n0; n <= n1; n++) {
        float f = float(n), rr = c*sqrt(f), a = f*ga;
        float wave = 0.5 + 0.5*sin(t*0.35 - rr*9.0 + 3.0*TAU*fract(f/34.0)/3.0);
        float s = mix(0.004, 0.0125, wave) * (0.6 + 0.5*rr);
        float d = length(p - rr*vec2(cos(a), sin(a)));
        float dot_ = sstep(s + px, s - px, d) * (0.25 + 0.5*wave) + 0.10*sstep(reach, 0.0, d)*wave;
        col += pal(rr*0.55 + f/34.0*0.12 + t*0.006) * dot_ * sstep(f, f + 30.0, grow);
    }
    return col;
}

// 4. Julia set fractal, slowly morphing
vec3 julia(vec2 p, float t, float px) {
    p = rot(p, 0.3 + t*0.01) * 1.45;
    float a = 2.05 + t*0.006;
    vec2 c = 0.7885 * vec2(cos(a), sin(a));
    vec2 z = p;
    float trap = 1e9, ring = 1e9, n = 0.0;
    for (int i = 0; i < 110; i++) {
        z = vec2(z.x*z.x - z.y*z.y, 2.0*z.x*z.y) + c;
        float m = dot(z, z);
        if (m > 256.0) break;
        trap = min(trap, min(abs(z.x), abs(z.y)));
        ring = min(ring, abs(sqrt(m) - 1.0/PHI));
        n += 1.0;
    }
    float m = max(dot(z, z), 1.0001);
    float sn = n + 1.0 - log2(max(log2(m)*0.5, 1e-4));
    float body = pow(clamp(sn/70.0, 0.0, 1.0), 0.85);
    vec3 col = pal(0.30 + sn*0.012 + t*0.004) * body * 0.75;
    col += pal(0.02 + t*0.004) * exp(-trap*38.0) * 0.40 * sstep(3.0, 14.0, n);
    col += pal(0.62) * exp(-ring*30.0) * 0.14 * sstep(3.0, 14.0, n);
    return col;
}

// 5. The digits of pi, each joined to the next around a ring of 0-9
const int DIG[80] = int[80](
    3,1,4,1,5,9,2,6,5,3,5,8,9,7,9,3,2,3,8,4,
    6,2,6,4,3,3,8,3,2,7,9,5,0,2,8,8,4,1,9,7,
    1,6,9,3,9,9,3,7,5,1,0,5,8,2,0,9,7,4,9,4,
    4,5,9,2,3,0,7,8,1,6,4,0,6,2,8,6,2,0,8,9);
vec2 pin(int i) {
    float a = (float(DIG[i]) + 0.10 + 0.80*float(i)/79.0) * TAU/10.0;
    return 0.80 * vec2(sin(a), cos(a));
}
vec3 piring(vec2 p, float t, float px) {
    p = rot(p, t * 0.010);
    vec3 col = vec3(0.0);
    float r = length(p), prog = t * 1.6;
    for (int i = 0; i < 79; i++) {
        float on = clamp(prog - float(i), 0.0, 1.0);
        if (on <= 0.0) break;
        vec2 a = pin(i), b = pin(i + 1);
        b = mix(a, b, max(on, 0.001));
        float d = seg(p, a, b);
        float fresh = exp(-max(prog - float(i) - 1.0, 0.0)*0.10);
        col += pal(float(DIG[i])/10.0) * glow(d, px) * (0.34 + 0.35*fresh);
    }
    float ang = fract(atan(p.x, p.y)/TAU) * 10.0;
    float arc = sstep(0.03, 0.06, fract(ang)) * sstep(0.97, 0.94, fract(ang));
    col += pal(floor(ang)/10.0) * sstep(0.007 + px, 0.007, abs(r - 0.835)) * arc * 0.6;
    return col * 0.85;
}

// 6. Sri Yantra: nine interlocking triangles inside two rings of lotus petals
// each triangle: height of its base, half its width, height of its tip
const vec3 SRI[9] = vec3[9](
    vec3( 0.750, 0.578, -0.125), vec3( 0.500, 0.686, -0.750), vec3( 0.292, 0.956, -1.000),
    vec3( 0.167, 0.329, -0.500), vec3( 0.042, 0.250, -0.250), vec3(-0.125, 0.330,  0.500),
    vec3(-0.250, 0.968,  1.000), vec3(-0.500, 0.720,  0.750), vec3(-0.750, 0.578,  0.292));
float petals(vec2 p, float n, float r0, float r1) {
    float r = length(p), a = abs(fract(atan(p.x, p.y)/TAU*n) - 0.5)*2.0;   // 0 mid-petal, 1 between
    float edge = r0 + (r1 - r0)*sqrt(max(1.0 - a*a, 0.0))*(1.0 - 0.35*a);
    return abs(r - edge) * 0.75;
}
vec3 sriyantra(vec2 p, float t, float px) {
    vec3 col = vec3(0.0);
    float R = 0.56;
    vec2 q = vec2(abs(p.x), p.y) / R;                    // it is the same left and right
    for (int i = 0; i < 9; i++) {
        vec3 s = SRI[i];
        float f = float(8 - i), on = sstep(f*2.5, f*2.5 + 8.0, t + 3.0);
        float d = min(seg(q, vec2(0.0, s.x), vec2(s.y, s.x)), seg(q, vec2(s.y, s.x), vec2(0.0, s.z))) * R;
        float w = 0.62 + 0.30*sin(t*0.3 + f*0.9);
        col += pal(0.02 + f*0.075 + t*0.005) * glow(d, px) * w * on;
    }
    col += pal(0.05) * glow(length(p), px) * 0.9;         // the bindu, the point at the centre
    float on = sstep(20.0, 32.0, t);
    col += pal(0.40 + t*0.005) * glow(abs(length(p) - R), px) * 0.6 * on;
    col += pal(0.50 + t*0.005) * glow(petals(p, 8.0, R, 0.70), px) * 0.6 * on;
    on = sstep(28.0, 42.0, t);
    col += pal(0.65 + t*0.005) * glow(abs(length(p) - 0.71), px) * 0.5 * on;
    col += pal(0.72 + t*0.005) * glow(petals(p, 16.0, 0.71, 0.84), px) * 0.6 * on;
    col += pal(0.05 + t*0.005) * glow(abs(length(p) - 0.87), px) * 0.6 * on;
    return col * 0.8;
}

// 7. Tube torus: a ring of circles that all lean on the centre
vec3 torus(vec2 p, float t, float px) {
    p = rot(p, t * 0.015);
    const float N = 24.0;
    float open = 0.43 + 0.05*sin(t*0.11);                // how far each circle sits from the centre
    float rad = 0.43, r = length(p);
    vec3 col = vec3(0.0);
    for (int i = 0; i < 24; i++) {
        float f = float(i), a = f/N*TAU;
        float on = sstep(f*1.2, f*1.2 + 6.0, t + 3.0);
        float w = 0.34 + 0.26*sin(t*0.35 - f/N*TAU*3.0);
        col += pal(r*0.55 + f/N*0.25 + t*0.006) * glow(abs(length(p - open*vec2(cos(a), sin(a))) - rad), px) * w * on;
    }
    return col * 0.75;
}

// 8. Platonic solids nested inside each other, turning in space
vec3 turn(vec3 v, float a, float b) { v.xz = rot(v.xz, a); v.yz = rot(v.yz, b); return v; }
vec2 flat_(vec3 v) { return v.xy * 2.6 / (2.6 - v.z); }   // simple perspective
float depth(vec3 a, vec3 b) { return 0.42 + 0.42*(a.z + b.z); }
vec3 ico(int i) {                                         // the 12 corners of an icosahedron
    float s = (i & 1) == 0 ? 1.0 : -1.0, u = (i & 2) == 0 ? PHI : -PHI;
    int k = i / 4;
    return (k == 0 ? vec3(0.0, s, u) : k == 1 ? vec3(s, u, 0.0) : vec3(u, 0.0, s)) / 1.9021130;
}
vec3 cube(int i) {
    return vec3((i & 1) == 0 ? 1.0 : -1.0, (i & 2) == 0 ? 1.0 : -1.0, (i & 4) == 0 ? 1.0 : -1.0) / 1.7320508;
}
vec3 octa(int i) {
    float s = (i & 1) == 0 ? 1.0 : -1.0;
    int k = i / 2;
    return k == 0 ? vec3(s, 0.0, 0.0) : k == 1 ? vec3(0.0, s, 0.0) : vec3(0.0, 0.0, s);
}
vec3 solids(vec2 p, float t, float px) {
    vec3 col = vec3(0.0);
    float a = t*0.10, b = 0.45 + 0.35*sin(t*0.05);
    float grow = sstep(26.0, 42.0, t);
    for (int i = 0; i < 12; i++) {
        vec3 u = turn(ico(i), a, b) * 0.82;
        for (int j = i + 1; j < 12; j++) {
            if (distance(ico(i), ico(j)) > 1.06) continue;   // joined corners only
            vec3 v = turn(ico(j), a, b) * 0.82;
            col += pal(0.62 + t*0.004) * glow(seg(p, flat_(u), flat_(v)), px) * max(depth(u, v), 0.10) * grow;
        }
    }
    grow = sstep(12.0, 26.0, t);
    for (int i = 0; i < 8; i++) for (int k = 0; k < 3; k++) {
        int j = i ^ (1 << k);
        if (j < i) continue;
        vec3 u = turn(cube(i), -a*1.3, b) * 0.60, v = turn(cube(j), -a*1.3, b) * 0.60;
        col += pal(0.34 + t*0.004) * glow(seg(p, flat_(u), flat_(v)), px) * max(depth(u, v), 0.12) * grow;
    }
    grow = sstep(0.0, 12.0, t + 2.0);
    for (int i = 0; i < 6; i++) for (int j = i + 1; j < 6; j++) {
        if (i/2 == j/2) continue;                         // opposite corners are not joined
        vec3 u = turn(octa(i), a*1.7, -b) * 0.34, v = turn(octa(j), a*1.7, -b) * 0.34;
        col += pal(0.03 + t*0.004) * glow(seg(p, flat_(u), flat_(v)), px) * max(depth(u, v)*1.3, 0.15) * grow;
    }
    return col * 0.95;
}

// 9. The golden spiral, falling endlessly into its own golden rectangles
vec3 golden(vec2 p, float t, float px) {
    float turns = t * 0.05;                               // rectangles passed so far
    float r = length(p);
    p = rot(p, 0.5 - turns*PI*0.5) * pow(PHI, -fract(turns)) * 2.1;
    p = rot(p, floor(turns)*PI*0.5);                      // whole steps look identical
    float unit = 2.1 * pow(PHI, -fract(turns));
    vec3 col = vec3(0.0);
    for (int k = -6; k < 12; k++) {
        float s = pow(PHI, float(k));
        vec2 q = rot(p, float(k)*PI*0.5) * s;             // into this rectangle's own frame
        float toScreen = 1.0/(s*unit);
        float n = float(k) + floor(turns);                // stays with its rectangle while it moves
        vec2 lo = vec2(-1.1708204, -0.2763932), corner = vec2(-0.1708204, -0.2763932);
        vec2 mid = lo + vec2(PHI, 1.0)*0.5, e = abs(q - mid) - vec2(PHI, 1.0)*0.5;
        float box = abs(length(max(e, 0.0)) + min(max(e.x, e.y), 0.0));
        float cut = seg(q, corner, corner + vec2(0.0, 1.0));
        col += pal(0.36 + n*0.05) * glow(min(box, cut)*toScreen, px) * 0.20;
        vec2 c = q - corner;                              // a quarter circle in every square
        float arc = (c.x <= 0.0 && c.y >= 0.0) ? abs(length(c) - 1.0) : min(length(c + vec2(1.0, 0.0)), length(c - vec2(0.0, 1.0)));
        float w = 0.75 + 0.25*sin(t*0.4 + n*0.8);
        col += pal(0.03 + n*0.03) * glow(arc*toScreen, px) * w;
    }
    return col * sstep(1.75, 0.85, r) * sstep(0.0, 0.035, r) * 0.95;
}

// 10. Islamic star pattern: rays crossing at the edges of a honeycomb
vec3 stars(vec2 p, float t, float px) {
    p = rot(p, t * 0.008);
    float S = 0.30;                                       // distance between star centres
    vec2 g = vec2(S, S*1.7320508);
    vec2 a = mod(p + g*0.5, g) - g*0.5, b = mod(p, g) - g*0.5;
    vec2 q = dot(a, a) < dot(b, b) ? a : b;               // nearest star centre
    float far = length(p - q);
    float ang = atan(q.y, q.x), sector = PI/3.0;
    ang = abs(mod(ang + sector*0.5, sector) - sector*0.5);
    q = length(q) * vec2(cos(ang), sin(ang));             // fold twelve ways onto one wedge
    vec3 col = vec3(0.0);
    float on = sstep(far - 0.05, far + 0.25, sstep(0.0, 40.0, t)*1.45);
    for (int i = 0; i < 2; i++) {
        // the crossing angle drifts, so the stars slowly open and close
        float th = (i == 0 ? 1.02 : 0.55) + 0.16*sin(t*0.09 - far*1.6 + float(i)*2.0);
        vec2 from = vec2(S*0.5, 0.0), dir = vec2(-cos(th), sin(th));
        float reach = from.x*0.5 / (dir.y*0.8660254 - dir.x*0.5);
        float d = seg(q, from, from + dir*reach);
        col += pal(0.05 + far*0.42 + float(i)*0.33 + t*0.006) * glow(d, px) * (i == 0 ? 0.80 : 0.45);
    }
    float breathe = 0.70 + 0.30*sin(t*0.25 - far*5.0);
    return col * on * breathe * sstep(1.45, 0.75, length(p)) * 1.7;
}

// 11. Quasicrystal: seven waves crossing, ordered but never repeating
vec3 quasi(vec2 p, float t, float px) {
    p = rot(p, t * 0.006);
    float k = 30.0 + 3.0*sin(t*0.03), v = 0.0;
    vec2 slope = vec2(0.0);
    for (int i = 0; i < 7; i++) {
        float a = float(i)*PI/7.0;
        vec2 d = vec2(cos(a), sin(a));
        float ph = dot(p, d)*k;                           // all in step at the centre: 14-fold symmetry
        v += cos(ph);
        slope -= d*k*sin(ph);
    }
    float r = length(p), steep = length(slope) + 6.0;
    vec3 col = vec3(0.0);
    for (int i = 0; i < 3; i++) {                         // contour lines at three heights
        float h = -1.2 + float(i)*1.7 + 0.9*sin(t*0.10);
        col += pal(0.04 + float(i)*0.30 + r*0.25 + t*0.006) * glow(abs(v - h)/steep, px) * (0.75 - 0.08*float(i));
    }
    col += pal(0.05 + t*0.006) * sstep(4.2, 7.0, v) * 0.35;
    float on = sstep(r - 0.05, r + 0.30, sstep(0.0, 35.0, t)*1.35);
    return col * on * sstep(1.05, 0.45, r) * 0.8;
}

void main() {
    vec2 size = uSize, pos = gl_FragCoord.xy / uSize;
    pos.y = 1.0 - pos.y;
    float mn = min(size.x, size.y);
    vec2 p = (pos - 0.5) * size / mn * 2.0;
    float px = 2.0 / mn;
    float t = uSceneTime;
    // drift slightly so nothing sits on the same pixels
    p += 0.03 * vec2(sin(uTime*0.031), cos(uTime*0.023));

    vec3 col;
    // the order here must match SCENES in src/scenes.rs
    switch (uScene) {
        case 0:  col = flower(p, t, px); break;
        case 1:  col = metatron(p, t, px); break;
        case 2:  col = phyllo(p, t, px); break;
        case 3:  col = julia(p, t, px); break;
        case 4:  col = piring(p, t, px); break;
        case 5:  col = sriyantra(p, t, px); break;
        case 6:  col = torus(p, t, px); break;
        case 7:  col = solids(p, t, px); break;
        case 8:  col = golden(p, t, px); break;
        case 9:  col = stars(p, t, px); break;
        default: col = quasi(p, t, px); break;
    }

    col *= sstep(0.0, FADE, t) * sstep(uSceneLength, uSceneLength - FADE, t);
    col = 1.0 - exp(-col * 1.25);                       // soft limit, no harsh whites
    col = col * uBright + (hash(pos*size) - 0.5)/255.0; // hides banding
    fragColor = vec4(max(col, 0.0), 1.0);
}
