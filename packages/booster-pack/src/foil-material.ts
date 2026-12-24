// Artwork coordinates run from the top. Share the printed edge with both masks.
export const SERIAL_TOP = 0.478;

const PRINT_INPUTS = /* glsl */ `
  uniform sampler2D uCardTex;
  uniform sampler2D uMaskTex;
  uniform sampler2D uNormalTex;
  uniform sampler2D uPatternTex;
  uniform int uFinish;
  uniform float uTiltX;
  uniform float uTiltY;
  uniform vec3 uLight1;
  uniform vec3 uLight2;
  uniform vec3 uNeonColor;
  uniform float uNeonRainbow;
  uniform int uPatternKind;
  uniform vec3 uBorderTint;
  uniform float uHasSerial;

  varying vec3 vWorldPos;
  varying vec3 vWorldNormal;
  varying vec3 vWorldTangent;
  varying vec3 vWorldBitangent;

  const float serialTop = ${SERIAL_TOP};
`;

const PAPER = /* glsl */ `
  varying vec2 vUv;
  const float PI = 3.14159265359;
  const float TAU = 6.28318530718;

  float hash12(vec2 p) {
    vec3 p3 = fract(vec3(p.xyx) * 0.1031);
    p3 += dot(p3, p3.yzx + 33.33);
    return fract((p3.x + p3.y) * p3.z);
  }

  float vnoise(vec2 p) {
    vec2 i = floor(p);
    vec2 f = fract(p);
    vec2 u = f * f * (3.0 - 2.0 * f);
    return mix(
      mix(hash12(i), hash12(i + vec2(1.0, 0.0)), u.x),
      mix(hash12(i + vec2(0.0, 1.0)), hash12(i + vec2(1.0, 1.0)), u.x),
      u.y
    );
  }

  vec3 airyThinFilm(float opdNm, float sat) {
    vec3 lambda = vec3(650.0, 532.0, 465.0);
    vec3 phase = TAU * (opdNm / lambda);
    vec3 c = 0.5 + 0.5 * cos(phase + vec3(0.0, 0.35, 0.72));
    c = pow(clamp(c, 0.0, 1.0), vec3(0.88));
    float lum = dot(c, vec3(0.2126, 0.7152, 0.0722));
    return mix(vec3(lum), c, sat);
  }

  float ggxSpec(vec3 N, vec3 V, vec3 L, float rough) {
    vec3 H = normalize(V + L);
    float ndh = max(dot(N, H), 0.0);
    float ndv = max(dot(N, V), 0.001);
    float ndl = max(dot(N, L), 0.001);
    float a = max(rough * rough, 0.002);
    float a2 = a * a;
    float denom = ndh * ndh * (a2 - 1.0) + 1.0;
    float D = a2 / (PI * denom * denom + 1e-5);
    float k = (rough + 1.0);
    k = (k * k) * 0.125;
    float gv = ndv / (ndv * (1.0 - k) + k);
    float gl = ndl / (ndl * (1.0 - k) + k);
    return min(D * gv * gl / (4.0 * ndv * ndl + 1e-4), 12.0);
  }

  // Satin stock and the security stamp also work without any material downloads.
  void renderPaper() {
    vec2 uv = vUv;
    vec2 aspUv = vec2(uv.x, uv.y * 1.396);

    vec3 srgbAlbedo = texture2D(uCardTex, uv).rgb;
    vec3 albedo = pow(max(srgbAlbedo, vec3(0.0)), vec3(2.2));
    vec4 mask = texture2D(uMaskTex, uv);
    vec4 normData = texture2D(uNormalTex, uv);

    float textProtect = mask.b;
    float holoStamp = mask.a;

    vec2 edgeBox = min(uv, 1.0 - uv);
    float innerCard = smoothstep(0.004, 0.016, edgeBox.x) * smoothstep(0.004, 0.014, edgeBox.y);
    float bottomCollector = smoothstep(0.006, 0.018, uv.y);
    float innerPlayfield = innerCard * bottomCollector;
    float outerBorder = 1.0 - innerPlayfield;

    float luma = dot(albedo, vec3(0.2126, 0.7152, 0.0722));
    float darkInk = 1.0 - smoothstep(0.04, 0.24, luma);
    float inkProtect = textProtect * darkInk;

    vec2 sobelXY = (normData.rg * 2.0 - 1.0);
    float paperGrain = normData.a * 2.0 - 1.0;

    vec3 T = normalize(vWorldTangent);
    vec3 B = normalize(vWorldBitangent);
    vec3 N0 = normalize(vWorldNormal);
    vec3 V = normalize(cameraPosition - vWorldPos);

    vec3 L1 = normalize(uLight1);
    vec3 L2 = normalize(uLight2);
    vec3 H1 = normalize(V + L1);

    float halfX = dot(H1, T);
    float halfY = dot(H1, B);
    float tiltAngle = (halfX * 1.85 + halfY * 1.35) + (uTiltY * 0.75 + uTiltX * 0.50);

    float diff1 = max(dot(N0, L1), 0.0);
    float diff2 = max(dot(N0, L2), 0.0);
    float baseLit = 0.72 + 0.24 * diff1 + 0.10 * diff2;
    vec3 col = albedo * mix(1.0, 0.74, inkProtect) * baseLit;

    float fiber = (vnoise(aspUv * 240.0) - 0.5) * 0.032 + paperGrain * 0.018;
    vec3 N = normalize(N0 + T * (sobelXY.x * 0.035 + fiber) + B * (sobelXY.y * 0.035 - fiber * 0.7));
    float rough = mix(0.64, 0.80, outerBorder);
    float s1 = ggxSpec(N, V, L1, rough) * 0.042 * (1.0 - inkProtect * 0.8);
    float s2 = ggxSpec(N, V, L2, rough + 0.10) * 0.022 * (1.0 - inkProtect * 0.8);
    col += vec3(1.0, 0.98, 0.95) * s1 + vec3(0.88, 0.93, 1.0) * s2;

    // Border-aware rim catchlight
    col += uBorderTint * outerBorder * ggxSpec(N0, V, L1, 0.34) * 0.08;

    // Authentic rare/mythic bottom oval holo stamp
    if (holoStamp > 0.04) {
      vec3 stampIri = airyThinFilm(380.0 + uv.x * 920.0 + tiltAngle * 520.0, 1.0);
      float stampSpec = ggxSpec(N0, V, L1, 0.12) * 0.82 + 0.52;
      col = mix(col, col * 0.22 + stampIri * stampSpec * 0.92, holoStamp * 0.90);
    }

    // Protected Serialized Plaque
    if (uHasSerial > 0.5) {
      float smx = smoothstep(0.086, 0.094, uv.x) * (1.0 - smoothstep(0.406, 0.414, uv.x));
      float sy = 1.0 - uv.y - serialTop;
      float smy = smoothstep(-0.004, 0.004, sy) * (1.0 - smoothstep(0.060, 0.068, sy));
      float serialMask = smx * smy;
      if (serialMask > 0.001) {
        float plaqueGold = smoothstep(0.28, 0.68, luma);
        float plaqueSpec = ggxSpec(N0, V, L1, 0.13) * 0.58 + 0.18;
        vec3 plaqueCol = albedo + vec3(1.0, 0.88, 0.46) * plaqueGold * plaqueSpec;
        col = mix(col, plaqueCol, serialMask);
      }
    }

    col = col / (1.0 + max(col - 1.18, 0.0) * 0.38);
    if (uWearLevel > 0.001) {
      col = applyMenuCardWear(col, uv);
    }
    gl_FragColor = vec4(col, 1.0);
    #include <tonemapping_fragment>
    #include <colorspace_fragment>
  }

`;

/** The same linear print response feeds the inspection stage and table lighting. */
export const FOIL_PRINT_GLSL = PRINT_INPUTS + /* glsl */ `
  // Packed linear microstructure and the visible spectrum LUT.
  uniform sampler2D uField;
  uniform sampler2D uSpectrum;
  uniform int uOriginalFrame;
  uniform vec2 uFrameConfidence;
  uniform vec2 uFocalPoint;

  float pulse(float x, float width) {
      return exp2(-x*x/(width*width));
  }
  vec3 spectrum(float phase, float blur) {
      float nm = 548.0 + 148.0*sin(phase);
      return texture2D(uSpectrum, vec2((nm-330.0)/450.0,blur)).rgb;
  }
  float interval(float x, float a, float b, float feather) {
      return smoothstep(a-feather,a+feather,x)*(1.0-smoothstep(b-feather,b+feather,x));
  }

  // Large shapes carry a shallow pressed shoulder. The narrower Sobel field
  // resolves the inside lip, where the foil turns back into the printed line.
  // Measure the shoulder in units of card width to keep it stable at any zoom.
  vec2 dieSlope(vec2 st, vec2 fine, float edge) {
      vec2 dx = vec2( .0031,0.);
      vec2 dy = vec2(0.,.00222);
      vec3 weights = vec3(.2126,.7152,.0722);
      vec2 coarse = vec2(
          dot(textureLod(uCardTex,st+dx,1.85).rgb-textureLod(uCardTex,st-dx,1.85).rgb,weights),
          dot(textureLod(uCardTex,st+dy,1.85).rgb-textureLod(uCardTex,st-dy,1.85).rgb,weights));
      // Suppress the small uncorrelated points in the paper grain.
      float continuity = smoothstep(.026,.175,length(coarse));
      vec2 g = 2.18*coarse + (.13+.56*continuity)*fine*smoothstep(.14,.78,edge);
      return -g*inversesqrt(.71+dot(g,g));
  }

  float impressionDepth() {
      if (uFinish==2) return 1.0;
      if (uFinish==14) return .96;
      if (uFinish==13 || uFinish==7 || uFinish==17) return .79;
      if (uFinish==16 || uFinish==12) return .65;
      if (uFinish==1) return .61;
      if (uFinish==8 || uFinish==5 || uFinish==3) return .26;
      return .40;
  }

  // A moving key and a broad, opposing reflector illuminate opposite walls.
  // Return signed light and shadow separately so even dark ink has a bright lip.
  vec3 pressResponse(vec2 slope, vec2 angle, vec3 V) {
      vec3 T = normalize(vWorldTangent), B = normalize(vWorldBitangent);
      vec3 N = normalize(vWorldNormal);
      vec3 H = normalize(V+normalize(uLight1));
      vec2 halfDir = vec2(dot(H,T),dot(H,B));
      vec2 lamp = vec2(.43,.82) + 1.36*angle + halfDir;
      lamp *= inversesqrt(.056+dot(lamp,lamp));
      vec3 surface = normalize(N+.49*(T*slope.x+B*slope.y));
      float cut = dot(slope,lamp);
      float returnLight = pow(max(0.,dot(surface,H)),80.);
      float fill = pow(max(0.,dot(surface,normalize(V+normalize(uLight2)))),63.);
      float spark = (returnLight + .56*fill)*smoothstep(.14,.67,length(slope));
      return vec3(max(0.,cut),max(0.,-cut),spark);
  }

  float sampleShoulder(vec2 st, vec2 offset) {
      return max(max(texture2D(uPatternTex,st+offset).a, texture2D(uPatternTex,st-offset).a),
                 max(texture2D(uPatternTex,st+offset.yx).a, texture2D(uPatternTex,st-offset.yx).a));
  }

  // The star and tapered arc sit on the lower rules keyline. Keep the mark
  // in card space, antialiased even on the small table and grid meshes.
  float shootingStar(vec2 uv) {
      // The portrait reference centers the star just above the bottom
      // keyline. The studio's retro frame has its rule at 1324 / 1482.
      vec2 center = uOriginalFrame == 3 ? vec2(.205,1.-1319./1482.) : vec2(.205,.114);
      vec2 s = (uv-center)*vec2(1.,1.396);
      float aa = max(.00065,.55*fwidth(s.x));
      vec2 a = abs(s);
      vec2 b = abs(vec2(s.x+s.y,s.x-s.y))*.7071;
      float rays = min(a.x+.052*a.y, a.y+.052*a.x);
      rays = min(rays, min(b.x,b.y)+.058*max(b.x,b.y));
      float star = (1.-smoothstep(.005-aa,.005+aa,rays))
                   * (1.-smoothstep(.083-aa,.103+aa,length(s)));
      float t = clamp(s.x/.306,0.,1.);
      float path = t*(.167-.150*t);
      float trail = (1.-smoothstep(-aa,aa,abs(s.y-path)-.010*(1.-t)))
                    *interval(s.x,0.,.306,aa);
      return max(star,trail);
  }

  // One broad diffraction band. Across a card width the response moves
  // from green through yellow and orange to red. The violet return overlaps
  // the red end, so the trailing edge turns purple without retracing the ramp.
  vec3 originalOrder(vec2 s, vec2 angle) {
      float rotation = .35 + .65*angle.x - .32*angle.y;
      vec2 axis = vec2(cos(rotation),-sin(rotation));
      float along = dot(s,vec2(-axis.y,axis.x));
      float across = dot(s,axis) + .13*along*along;
      float t = clamp(.48 + across*.93,0.,1.);
      float nm = 517. + 124.*min(t,.86) + 9.*smoothstep(.57,.72,t);
      vec3 hue = texture2D(uSpectrum,vec2((nm-330.)/450.,.22)).rgb;
      hue = pow(hue,vec3(1.55));
      hue = mix(hue,spectrum(-.94,.19),.85*smoothstep(.73,.96,t));
      float edge = interval(across,-.54,.55,.18);
      return hue*edge*pulse(along+.29,.65);
  }

  // Original portrait foils have opaque white underprint beneath the art
  // and rules. The silver sheet shows through the surrounding colored ink.
  vec3 originalFoil(vec2 uv, vec3 ink, float luma, vec2 angle) {
      vec2 p = (uv-.5)*vec2(1.,1.396);
      float y = 1.-uv.y;
      float windows = interval(uv.x,.102,.898,.005) *
          (interval(y,.092,.549,.005)+interval(y,.599,.893,.005));
      // The custom frame has narrower borders and a separate art bevel.
      if (uOriginalFrame == 3) {
          windows = interval(uv.x,.105,.895,.004)*interval(y,.095,.546,.003)
                  + interval(uv.x,.098,.907,.005)*interval(y,.597,.893,.003);
      }
      float d = uOriginalFrame == 3 ? min(.457-abs(p.x),.647-abs(p.y))
                                     : min(.449-abs(p.x),.645-abs(p.y));
      float frame = smoothstep(-.002,.003,d);
      float labels = max(interval(y,.04,.091,.004),interval(y,.896,.959,.004));
      labels = max(labels,interval(y,.549,.599,.004));
      float letters = smoothstep(.64,.92,luma)*labels;
      float plate = frame*(1.-windows)*(1.-letters);
      vec3 grain = texture2D(uField,uv).rgb;

      // Move the reflection across the plate as the card tilts. Grain
      // perturbs the surface slightly without splitting the spectrum.
      vec2 s = p + angle*vec2(1.18,1.55);
      s += (grain.rg-.5)*vec2(.021,.014);
      vec3 order = originalOrder(s,angle);
      float polish = .74+.49*grain.g+.32*grain.b;
      vec3 silver = vec3(1.,.96,.89);
      float roll = pulse(s.x+.32*s.y-.25,.36);
      vec3 light = order*polish;
      // The silver ground is darker away from the reflection. Its image
      // stays visible through translucent ink, including on dark frames.
      vec3 through = sqrt(ink)*(.17+.83*luma);
      float peak = min(1.,max(order.r,max(order.g,order.b)) + .40*order.b);
      vec3 metal = ink*(.48+.32*roll)*(1.-.97*smoothstep(.07,.98,peak)) + silver*.055*roll*through;
      metal += light*(through*1.55+.20);
      metal = mix(metal,ink,.075*labels);
      vec3 result = mix(ink,metal,plate);
      // No colored diffraction on the black edge. A neutral surface
      // reflection can cross the opaque windows without obscuring print.
      result = mix(min(ink,vec3(.006)),result,frame);
      vec2 glint = (s-vec2(.31,-.16))*vec2(6.,8.);
      result += silver*exp2(-dot(glint,glint))*(.082-.064*windows)*polish;
      // On shared scans, let the exposed star go dark between flashes.
      // Dedicated foil scans already carry the printed mark.
      vec3 stamp = silver*(.085+.24*roll)+light*1.58;
      return mix(result,stamp,uOriginalFrame==2 ? 0. : shootingStar(uv));
  }

  vec3 fullFoil(vec2 uv, vec3 base, vec3 ink, float luma, vec2 angle, vec3 V, vec2 view) {
      vec2 p = (uv-.5)*vec2(1.,1.396);
      vec3 features = texture2D(uNormalTex,uv).rgb;
      vec4 mask = texture2D(uMaskTex,uv);
      vec2 edge = min(uv,1.-uv)*vec2(1.,1.396);
      float d = min(edge.x,edge.y);
      float lip = pulse(d-.003,.0019);
      float shift = angle.x*.68 + angle.y*.41;
      float diagonal = dot(p,vec2(.86,-.57));
      float q = diagonal-.76*shift+.08;
      float sheen = pulse(q,.165)+.53*pulse(q+.57,.085)+.37*pulse(q-.68,.18);
      float roll = 6.9*diagonal-7.4*shift+1.1;
      vec3 iri = spectrum(roll,.47);
      vec3 soft = vec3(1.,.966,.90);
      float relief = dot(features.rg-.5,normalize(vec2(.54,.84)+angle*.42));
      float edgeLight = max(0.,relief);
      float lumEdge = features.b;
      // Fade out the standard text boxes if the scan has no art keyline.
      // For unconventional frames, rely on the local ink mask instead.
      float y = 1.-uv.y;
      float column = interval(uv.x,.067,.933,.021);
      float name = interval(y,.047,.099,.012)*column;
      float standard = uFrameConfidence.x;
      float land = uFrameConfidence.y;
      float typeLine = (standard*interval(y,.569,.61,.014) + land*interval(y,.813,.887,.018))*column;
      float rules = standard*interval(y,.627,.92,.023)*column;
      float face = interval(y,.113,.89-.337*standard-.083*land,.02);
      float stats = standard*interval(y,.897,.952,.008)*interval(uv.x,.787,.941,.014);
      float labels = max(max(name,typeLine),max(rules,stats));
      labels = max(labels,(1.-standard-land)*mask.b);
      vec2 focusUV = (vec2(uv.x,y)-uFocalPoint)*vec2(1.,1.396);
      float focus = exp2(-dot(focusUV,focusUV)*46.);
      // A pair of low-pass pigment estimates keeps the structural highlights
      // tied to the original brushwork without picking up the scan halftone.
      vec3 localInk = textureLod(uCardTex,uv,2.4).rgb;
      vec3 wash = textureLod(uCardTex,uv,4.4).rgb;
      float detail = dot(localInk-wash,vec3(.2126,.7152,.0722));
      float ridge = smoothstep(.02,.21,detail);
      float trough = smoothstep(.01,.20,-detail);
      float substrate = smoothstep(.072,.207,luma)*smoothstep(.007,.032,d)*smoothstep(.060,.082,uv.y);
      float text = labels*max(smoothstep(.1,.52,lumEdge),smoothstep(.68,.94,luma));
      float foil = substrate*(1.-.83*labels)*(1.-.91*text)*(1.-.96*mask.b*labels);
      foil *= (1.-.85*focus)*(1.-.46*trough);
      float trans = smoothstep(.07,.71,luma);
      float exposure = .034+.93*trans*mix(trans,1.,.25);
      vec3 plate = texture2D(uField, uv).rgb;
      vec3 light = vec3(0.);
      vec3 pigment = vec3(1.);
      float flares = 0.;
      float polish = .054;
      vec3 rim = iri;

      // Rolled silver with one coherent reflection. A blue diffraction
      // order overlaps the red one on one side of the moving white strip.
      if (uFinish == 1) { // traditional
          float grain = plate.g-.5;
          float walk = .79*p.x+.61*p.y+.67*angle.x-.26*angle.y
                     -.09+.032*(plate.r-.5)+.014*grain;
          float lane = fract(walk+.5)-.5;
          float sweep = pulse(lane,.191);
          float line = pulse(lane-.024,.041);
          float silver = .135+.60*sweep+.22*line;
          float order = .5+.5*cos(6.283185*(walk+.13));
          vec3 violet = spectrum(-.84,.37);
          vec3 magenta = spectrum(1.06,.54)*.84 + violet*.83;
          vec3 turquoise = spectrum(-.292,.62)*.99 + violet*.28;
          vec3 tint = mix(turquoise,magenta,order);
          tint = mix(tint,spectrum(6.283185*walk-.78,.71),.13);
          tint = max(vec3(0.),1.16*tint-.09);
          vec3 shine = mix(tint,soft,.062+.43*line);
          pigment = vec3(.95+.16*grain)+.11*tint;
          exposure = mix(exposure,.82,.25);
          light = shine*silver*(1.+.58*grain);
          light += mix(soft,tint,.36)*(.11*line+.16*ridge*sweep);
          flares = max(plate.b-.29,0.)*(.11+.53*sweep)*(.34+.66*trans);
          rim = tint;
          polish = .015;
      } else if (uFinish == 3) { // galaxy
          // The grain at the surface stays fixed. Two layers appear behind it.
          vec3 depth = texture2D(uField, uv+view*vec2(.058,.041)).rgb;
          float mist = mix(plate.b,depth.b,.64);
          float phase = dot(p,vec2(3.,-2.8))+shift*4.1+mist*1.4;
          vec3 dust = mix(vec3(.145,.035,1.),vec3(.01,.86,1.),.5+.5*sin(phase));
          dust = mix(dust,vec3(.97,.14,.72),.5+.5*cos(phase*1.5));
          float sweep = .26+.82*pulse(q,.25)+.40*pulse(q+.61,.15);
          pigment = mix(vec3(.98),vec3(.45,.46,.70),.65+.18*mist);
          light = (.73*mist*sweep+.02)*dust + iri*.09*sheen;
          float flash = .5+.5*cos(uv.x*33.+uv.y*23.+shift*13.);
          float stars = plate.r*(.32+5.71*flash*flash+1.25*sheen)+depth.g*(.12+1.92*sweep);
          // A narrow outer bloom surrounds only the strongest diffraction peaks.
          stars += textureLod(uField,uv,3.1).r*flash*flash*.89;
          light += stars*mix(vec3(.84,.94,1.),spectrum(phase*3.,.37),.34)/exposure;
          flares = .94*plate.r*(.2+flash);
          light += dust*(.23+.61*sweep)*mist*mist/(.57+exposure);
          rim = dust;
      } else if (uFinish == 4) { // surge
          vec2 slope = plate.rg*2.-1.;
          float a = shift*5.6 + dot(p,vec2(-2.,3.))+.56;
          float lit = .5+.5*dot(slope,vec2(sin(a),cos(a)));
          float filament = plate.b;
          vec3 prismatic = spectrum(roll*.78+dot(slope,vec2(.96,1.28))+.34,.37);
          float silk = lit*lit*(.2+.8*lit);
          pigment = .71+.14*prismatic+.13*lit;
          light = (.015+.77*silk+.61*filament*lit)*mix(prismatic,soft,.23)*(.56+.74*sheen);
          light += soft*(.48*pow(lit,25.)+.71*silk*filament)*(.38+.86*sheen);
          flares = .072*filament*lit*trans;
          light += .4*prismatic*silk*sheen;
          rim = prismatic;
      } else if (uFinish == 5) { // fractured
          // Each triangle has its own optical axis. Its interior and bevel
          // reflect different parts of the same pair of studio strips.
          vec2 normal = (plate.rg-.5)*2.;
          float facet = dot(normal,vec2(.73,-.39));
          float lamp = facet+dot(p,vec2(.51,.16))-shift*.93;
          float flash = pulse(lamp,.149)+.56*pulse(lamp-.47,.098)+.45*pulse(lamp+.54,.14);
          vec3 gem = spectrum(dot(normal,vec2(2.4,3.2))+roll*.52+angle.y*1.35,.21);
          vec3 bevel = mix(vec3(1.),spectrum(roll+facet*4.,.78),.47);
          pigment = .64+.19*flash+.38*gem;
          float sparkle = pulse(lamp-.02,.038)*pulse(normal.y+.165+angle.y*.26,.28);
          light = gem*(.055+1.31*flash)*(.50+.8*sheen);
          light += bevel*(plate.b*(.028+1.27*flash)+.23*pulse(lamp,.049));
          flares = .47*plate.b*flash*trans+.34*sparkle;
          rim = bevel;
      } else if (uFinish == 7) { // gilded
          vec2 r = vec2(p.x,p.y-.215);
          float theta = atan(r.y,r.x);
          float radial = .5+.5*cos(2.*theta-3.2*shift+1.24);
          float fan = radial*radial;
          float strip = pulse(q,.105)+.69*pulse(q+.59,.06)+.35*pulse(q-.5,.082);
          float warm = smoothstep(-.02,.21,base.r-base.b);
          float filigree = plate.r*(.19+.81*plate.b)+plate.g*fan*.60;
          float amount = clamp(.13+.50*warm+.16*ridge+.32*filigree,0.,1.);
          float gleam = .12+.70*fan+.86*strip+.47*plate.g;
          vec3 bronze = vec3(.68,.29,.048);
          vec3 gold = vec3(1.,.626,.132);
          vec3 leaf = mix(bronze,gold,smoothstep(.1,.94,gleam));
          float gild = mix(.98,amount,face);
          float leafEdge = smoothstep(.05,.18,detail+.17*edgeLight);
          float chasing = (.26+.62*strip+.46*fan)*leafEdge;
          pigment = mix(vec3(.95),vec3(.73,.382,.056),gild);
          // Actual foil stamping on the frame has alternating gold and umber
          // reflections. Expose only the filaments in the illustration itself.
          float wrap = .50+.50*cos(14.*q+plate.g*.64+relief*.32);
          float edgePlate = (1.-face)*(1.-labels);
          float medallion = smoothstep(.18,.81,plate.r+.14*plate.g);
          pigment *= mix(1.,.14+.51*wrap+.27*medallion,edgePlate);
          light = leaf*gild*(.02+.22*gleam+1.08*filigree*gleam);
          light *= 1.-.76*edgePlate;
          light += edgePlate*(gold*.52*medallion+vec3(1.,.82,.39)*pow(wrap,11.)*1.39);
          light += gold*chasing*(.52+.67*warm);
          light += vec3(1.,.92,.64)*(.35*strip*strip+.18*fan)*gild;
          flares = .31*filigree*strip*trans;
          rim = gold;
      } else if (uFinish == 15) { // ripple
          vec3 focus = texture2D(uField,uv+view*vec2(.053,.038)).rgb;
          float t = sin(shift*3.35+p.y*2.);
          float rays = mix(focus.g, t<0.?focus.r:focus.b,abs(t));
          float caustic = smoothstep(.315,.622,rays);
          float crest = smoothstep(.42,.72,rays);
          vec3 lagoon = mix(vec3(.018,.23,1.),vec3(.03,1.,.79),.5+.5*sin(roll*.7+5.*rays));
          vec3 causticTint = mix(vec3(.29,.85,1.),vec3(1.,1.,.90),crest);
          pigment = mix(vec3(.54,.79,.99),vec3(.89,.96,.93),caustic);
          light = lagoon*(.021+.16*sheen+.04*rays)+.027*iri*sheen;
          light += causticTint*caustic*(.38+.85*sheen)+.095*edgeLight;
          flares = .67*crest*trans;
          // Edges of the focused channel separate into blue and gold.
          light += (focus.r>focus.b ? vec3(.15,.57,1.) : vec3(.98,.79,.32))
                *smoothstep(.46,.67,max(focus.r,focus.b))*(.13+.42*sheen);
          rim = lagoon;
      } else if (uFinish == 2) { // etched
          // A matte recess interrupted by burnished patches. Keep most of the
          // flake return on the frame, with a second, narrower band in the art.
          float grain = plate.r-.5;
          float bare = 1.-face*column;
          float striation = dot(p,vec2(.92,.49))+.69*angle.x-.32*angle.y-.095;
          float offset = striation+.092*grain;
          float band = pulse(offset,.172)+.71*pulse(offset+.6,.125)+.6*pulse(offset-.64,.15);
          float needle = pulse(offset-.055,.037)+.71*pulse(offset+.57,.026);
          float flake = pulse(plate.g-.5-.49*shift+.19*diagonal,.052)*plate.b;
          float polished = pulse(offset+.025,.052)*(.68+.32*plate.g);
          float warm = smoothstep(-.16,.26,base.r-base.b+.11*sin(5.*striation)+grain*.10);
          vec3 metal = mix(vec3(.71,.87,1.),vec3(1.,.78,.43),warm);
          vec3 satin = mix(metal,ink+.14,.36);
          float burnish = .31+.41*bare+.34*ridge+.33*lumEdge;
          float polishMask = (1.+grain*.93)*(.44+1.02*band+.48*needle);
          exposure = mix(exposure,.86,.34+.23*bare);
          pigment = vec3(.88+.27*grain+.09*band-.24*bare);
          light = satin*(.042+.11*band+burnish*.55*polishMask);
          light += metal*(bare*(.25*band+.78*needle)+.14*band+.175*needle);
          light += soft*(.072*band+.26*needle)*(.29+.71*ridge);
          light += mix(soft,metal,.42)*polished*(.16+.51*lumEdge+.38*bare);
          flares = flake*(.085+.77*band+bare*.64)*(.45+.55*trans);
          rim = metal;
          polish = .009;
      } else if (uFinish == 6) { // halo
          vec2 radial = p-vec2(0.,.233);
          float a = atan(radial.y,radial.x);
          float phase = 5.5*shift+.66*sin(2.*a-angle.x);
          float lightArc = .5+.5*cos(2.*a+shift*2.1-.32);
          vec2 disk = 2.*plate.rg-1.;
          float ring = .5+.5*dot(disk,vec2(sin(phase),cos(phase)));
          vec3 pearl = spectrum(length(radial)*14.-phase+.72*disk.x,.73);
          vec3 shell = mix(vec3(.09,.99,.78),vec3(.84,.36,1.),.5+.5*sin(a+phase));
          float ribbon = lightArc*.67+.44;
          pigment = .69+.26*pearl+.14*ring;
          light = (.26*shell+.49*pearl+.25*soft)*(.026+.59*ring*ring+.42*plate.b)*ribbon;
          light += soft*(.38*pow(max(ring,0.),16.)+.26*ring*plate.b)*ribbon;
          rim = pearl;
      } else if (uFinish == 8) { // neon ink
          // Fluorescent ink follows the painted contours. The paper under the
          // saturated lines stays dark instead of washing white through the art.
          vec3 neon = uNeonColor*uNeonColor;
          if (uNeonRainbow>.5) {
              vec3 tri = mix(vec3(.98,.026,.37), vec3(.03,.98,.93),smoothstep(-.29,-.03,p.x+.22*angle.x));
              tri = mix(tri,vec3(1.,.56,.022),smoothstep(.034,.32,p.x+.22*angle.x));
              neon = uNeonColor.b<.7 ? tri : spectrum(roll*.84+.74*plate.r,.20);
          }
          float mark = smoothstep(.22,.83,lumEdge)*(.51+.49*edgeLight);
          float hot = (.84*ridge+.82*mark+.42*smoothstep(.59,.91,luma))*(.84+.34*sheen);
          float glow = smoothstep(.04,.36,length(wash-base))*.22;
          pigment = vec3(.37+.23*plate.r)+neon*.18;
          exposure = max(exposure,.41);
          light = neon*(.054+.14*plate.r+hot*(.77+.67*plate.g)+glow);
          light += (.42*soft+neon*.83)*plate.b*hot;
          rim = neon;
      } else if (uFinish == 9) { // pattern foil
          // Alpha is the emboss height. Its gradient lights the stamped edges.
          vec2 stamp = uPatternKind==4 ? uv : uv*vec2(1.,1.396)*(uPatternKind==2 ? 1.72:1.48);
          vec4 tile = texture2D(uPatternTex,stamp);
          float height = tile.a;
          vec2 eps = vec2(1./512.,0.);
          vec2 bevel = vec2(texture2D(uPatternTex,stamp+eps.xy).a-texture2D(uPatternTex,stamp-eps.xy).a,
                            texture2D(uPatternTex,stamp+eps.yx).a-texture2D(uPatternTex,stamp-eps.yx).a);
          if (uPatternKind == 3) {
              // Pick up the shoulders of fine line stamps under minification.
              float surround = sampleShoulder(stamp,eps);
              height = max(height,.82*surround);
          }
          float directional = dot(bevel,vec2(cos(shift*2.+1.),sin(shift*2.+1.)));
          float shine = .32+.81*sheen+.35*plate.r;
          vec3 enamel = mix(vec3(.69,.85,1.),iri,.54);
          if(uPatternKind==1) enamel = mix(tile.rgb,iri,.33);
          if(uPatternKind==2) enamel = mix(vec3(1.,.54,.12),vec3(.17,1.,.76),plate.r);
          if(uPatternKind==3) enamel = mix(vec3(1.,.77,.15),iri,.32);
          if(uPatternKind==4) enamel = mix(vec3(.56,.17,1.),vec3(1.,.57,.083),plate.r);
          if(uPatternKind==5) enamel = mix(vec3(1.,.68,.18),vec3(1.,.98,.84),plate.r);
          float positive = max(0.,directional);
          pigment = vec3(.92-.31*height+.22*min(0.,directional));
          light = (.029+.116*sheen)*mix(soft,iri,.32);
          light += enamel*height*shine*(.56+.34*plate.g+.46*plate.b)+soft*positive*.54*shine;
          if (uPatternKind==1 || uPatternKind==3) {
              float reliefInk = smoothstep(.26,.70,height);
              vec3 foilInk = uPatternKind==3 ? vec3(1.,.68,.095) : enamel;
              light += foilInk*(.17+.44*shine)*reliefInk/max(exposure,.16);
              pigment *= 1.-.36*reliefInk;
          }
          flares = (.076*height+.17*positive)*shine;
          rim = enamel;
      } else if (uFinish == 10) { // double rainbow
          float d1 = dot(p,vec2(.91,-.48))-.73*shift+.092+.085*(plate.r-.5);
          float d2 = dot(p,vec2(.76,.65))+.56*shift-.21+.067*(plate.g-.5);
          float first = pulse(d1,.243)+.62*pulse(d1-.65,.19);
          float second = pulse(d2,.202)+.66*pulse(d2+.61,.136);
          vec3 a = spectrum(9.6*d1+.5,.26);
          vec3 b = spectrum(10.7*d2+2.8,.41);
          pigment = .78+.15*(a*first+b*second)+.10*plate.g;
          light = (.02+.67*first)*mix(a,soft,.17)+(.02+.59*second)*mix(b,soft,.16);
          light += soft*(.26*pulse(d1,.023)+.22*pulse(d2,.018)+.56*plate.b*max(first,second));
          flares = .32*plate.b*trans;
          rim = mix(a,b,.5);
      } else if (uFinish == 11) { // confetti
          vec3 chips = texture2D(uField,(uv-.5)*.72+.5+.008*view).rgb;
          float sparkle = pulse(chips.r-.5-.35*angle.x-.15*diagonal,.136);
          vec3 hue = spectrum(8.4*chips.g+4.6*shift+1.5*chips.r,.21);
          float glitter = smoothstep(.48,.95,chips.b);
          pigment = .91-chips.b*.36+hue*.23*chips.b;
          light = (.03+.11*sheen)*mix(soft,iri,.29);
          light += hue*chips.b*(1.06+2.24*sparkle)*(.78+.85*sheen);
          light += hue*chips.b*.27/max(.12,exposure);
          light += soft*(.28+.96*sparkle)*glitter;
          flares = (.12+.37*sheen)*chips.b*sparkle;
          rim = iri;
      } else if (uFinish == 12) { // oil slick
          float thickness = 13.6*plate.r+3.9*shift+1.2*plate.b;
          float oil = .5+.5*cos(thickness+roll*.46);
          vec3 petrol = spectrum(thickness,.31);
          petrol = mix(petrol,vec3(.033,.18,.46),.23);
          float trace = .28*plate.g+.74*ridge+.28*edgeLight;
          float varnish = pulse(q+.12*(plate.r-.5),.062);
          pigment = .32+.42*petrol+.24*oil;
          light = petrol*(.15+.91*oil*oil+.52*trace)*(.48+1.08*sheen);
          light += vec3(.87,.95,1.)*(.34*varnish+.36*trace*sheen);
          rim = petrol;
      } else if (uFinish == 13) { // textured
          // Narrow opposed walls catch a rotating light on alternate edges.
          vec2 slopes = 2.*plate.rg-1.;
          float angleOfCut = 4.4*shift+plate.b*5.3+1.3*relief;
          float bevel = dot(slopes,vec2(sin(angleOfCut),cos(angleOfCut)));
          float groove = max(0.,bevel);
          vec3 tint = mix(vec3(.53,.82,1.),spectrum(roll*.71+plate.b*4.,.77),.45);
          pigment = vec3(.92+.155*bevel);
          light = tint*(.043+.28*groove*groove+.36*edgeLight)*(.45+.86*sheen);
          light += soft*pow(groove,9.)*.22*sheen;
          rim = tint;
      } else if (uFinish == 14) { // raised foil
          // Satin paper between raised contours. The crest and the shadow are
          // registered to strokes in the illustration rather than to a frame box.
          float high = smoothstep(.058,.175,detail+.16*lumEdge);
          float edgeGilt = clamp(.77*high+.44*edgeLight+.19*plate.b*lumEdge,0.,1.);
          float direction = pulse(q+.09*(plate.r-.5),.14)+.64*pulse(q+.55,.077);
          float ridgePolish = .48+.91*direction+.68*edgeLight+.51*plate.g;
          vec3 foilGold = mix(vec3(.72,.29,.035),vec3(1.,.73,.23),smoothstep(.6,1.5,ridgePolish));
          pigment = mix(vec3(.91),vec3(.69,.34,.052),edgeGilt);
          pigment *= 1.-.38*trough;
          light = edgeGilt*foilGold*ridgePolish*(.65+.67*plate.r);
          light += vec3(1.,.89,.48)*edgeGilt*direction*.56;
          flares = .22*direction*edgeGilt*plate.b;
          rim = foilGold;
      } else if (uFinish == 16) { // first place
          vec2 r = p-vec2(0.,.23);
          float a = atan(r.y,r.x)-shift;
          float fan = pow(.5+.5*cos(2.*a-.85),3.);
          float reflected = .5+.5*cos(16.*q+.45*plate.b+.4*relief);
          float stripe = pow(reflected,10.)+.65*pulse(q+.52,.025);
          float ray = .60*plate.r+.40*plate.g;
          vec3 gold = mix(vec3(.92,.39,.027),vec3(1.,.76,.22),ray);
          float emboss = .38+.60*fan+.44*reflected+.44*ray;
          pigment = mix(vec3(.39,.12,.01),vec3(.93,.61,.115),reflected);
          light = gold*emboss*(.25+.46*ray+.38*fan);
          light += vec3(1.,.88,.49)*(.87*stripe+.51*ridge+.22*edgeLight);
          flares = stripe*.19*plate.b;
          rim = gold;
      } else if (uFinish == 17) { // silver scroll
          float brush = plate.r-.5;
          float az = dot(p,vec2(.44,.97))+.61*angle.y-.38*angle.x+.055*brush;
          float swath = pulse(az-.23,.165)+.74*pulse(az+.31,.107);
          float sharp = pulse(az-.14,.028)+.67*pulse(az+.39,.018);
          float scroll = plate.g*(.56+.76*swath);
          vec3 silver = vec3(.72,.85,.98);
          float frame = 1.-face*column;
          float mirror = (.56+.8*brush+.41*plate.b);
          pigment = mix(vec3(.72,.79,.88),vec3(.36,.46,.61),frame);
          light = silver*(.055+.33*swath+.17*scroll+.51*edgeLight)*mirror;
          light += soft*(.41*sharp+.16*ridge)+silver*frame*(.34+.54*swath+.41*scroll);
          // Bright opposing mill cuts wind along the long edges. The strip
          // reflection of bare metal is stronger than that under printed ink.
          float border = frame*(1.-labels);
          float along = (edge.x<edge.y ? p.y : p.x);
          float lathe = d*318.+sin(along*42.)*3.6;
          float cut = pow(.5+.5*cos(lathe),5.);
          float counter = pow(.5+.5*cos(d*345.-sin(along*42.)*3.6),7.);
          float filigree = max(cut,counter);
          float plateLight = .091+.52*filigree+.67*swath+1.32*sharp;
          light += silver*border*plateLight*mirror/max(.089,exposure);
          light += mix(soft,silver,.69)*(.16*ridge+.25*scroll+.29*sharp);
          pigment *= 1.-.39*border;
          flares = .24*sharp*plate.b;
          rim = silver;
      }

      vec3 lit = ink*pigment;
      float stripCatch = pulse(q+.06,.024)+.33*pulse(q+.092,.008);
      light += mix(soft,rim,.36)*stripCatch*(.038+.32*edgeLight);
      lit *= .86+.12*sheen+.18*ridge;
      // The highlights are printed thinly. A very narrow specular return
      // traces them as the plate rotates.
      light += mix(rim,soft,.46)*(.12+.55*sheen)*ridge*(.26+edgeLight);
      vec3 energy = light*exposure + soft*(polish*sheen*trans + flares);
      // Film laid under printed pigments. Dark inks absorb the return. The
      // highlight shoulder approaches white continuously at a grazing angle.
      energy *= (.64+.59*ink);
      lit = lit+(1.-lit)*(1.-exp(-max(energy,vec3(0.))));
      vec3 result = mix(ink,lit,foil);
      // Only a grazing reflection on the black die-cut stock.
      result += (1.-smoothstep(.008,.060,d))*(.001+.014*sheen)*mix(soft,rim,.57);
      result += .015*stripCatch*(1.-labels)*trans;
      result += lip*(.015+.17*sheen)*mix(soft,rim,.63);
      // No pigment displacement. The narrow specular lip and the shadow of
      // its opposing wall fall either side of the printed contour.
      vec2 slope = dieSlope(uv,features.rg*2.-1.,lumEdge);
      vec3 walls = pressResponse(slope,angle,V);
      float stock = smoothstep(.022,.043,d)*smoothstep(.053,.085,uv.y);
      float recess = (.51*max(name,typeLine)+.36*stats+.15*rules)*(1.-mask.b);
      float printed = stock*(1.-labels+recess)*(1.-.36*focus)*(1.-mask.a);
      float depth = impressionDepth()*printed;
      float glancing = pulse(q,.29)+.63*pulse(q+.53,.16)+.48*pulse(q-.57,.22);
      float bright = walls.x*(.18+.23*glancing)+walls.z*.78;
      // Narrow catches on the lip of each stamped outline.
      if (uFinish==2 || uFinish==14 || uFinish==1) {
          float glint = pow(max(0.,walls.x),4.)*lumEdge;
          bright += .48*glint*(.16+.84*glancing);
      }
      float shadow = min(.76,.83*walls.y+.093*length(slope));
      vec3 edgeMetal = mix(soft,clamp(rim,0.,1.),uFinish==2?.68:.27);
      float surfaceTint = uFinish==8 ? .42 : 1.;
      result *= 1.-shadow*depth;
      result += (1.-result)*edgeMetal*depth*bright*(.29+.71*trans)*surfaceTint;
      // Keep the ink crest crisp even as the reflection brightens. Recover
      // detail on the scale of the printed keyline, below the broad shoulder.
      float keyline = dot(base-localInk,vec3(.2126,.7152,.0722));
      float pressure = stock*impressionDepth()*(.82+.18*glancing)*(1.-mask.a);
      float cutDepth = smoothstep(.016,.215,-keyline);
      float crest = smoothstep(.041,.25,keyline);
      result *= 1.-pressure*cutDepth*(.54-.24*labels);
      result += (1.-result)*edgeMetal*pressure*crest*(.146+.29*walls.x);
      if (uFinish==1 || uFinish==2) {
          // A continuous sheet visible at the cut and between typeset lines.
          // Leave the small collector lines, stamp and printed letters intact.
          float edgeStock = (1.-smoothstep(.028,.055,d))*smoothstep(.004,.015,d);
          edgeStock = max(edgeStock,(1.-smoothstep(.023,.067,uv.y))*smoothstep(.004,.012,uv.y));
          float gloss = .31+.69*glancing;
          float surround = edgeStock*(1.-smoothstep(.08,.40,luma))*(1.-mask.a);
          float paper = labels*trans*(1.-mask.b)*(1.-.54*lumEdge);
          // Looking into the lamp reveals the engraved profile. A smooth
          // section reflects the source while the inclined walls turn away.
          vec3 H = normalize(V+normalize(uLight1));
          float aligned = max(0.,dot(H,normalize(vWorldNormal)));
          float source = pow(aligned,72.);
          float planar = 1.-smoothstep(.07,.68,length(slope));
          float flashed = (.085+.39*planar)*source*stock*(1.-mask.a);
          flashed *= (.45+.55*trans)*(1.-.91*labels)*(1.-.48*focus);
          result += (1.-result)*flashed*mix(soft,rim,.21)*(uFinish==1?1.:.69);
          if (uFinish==1) {
              vec3 tint = clamp(rim,0.,1.);
              result *= 1.-surround*.74;
              result *= 1.-.18*foil*(1.-smoothstep(.12,.55,luma));
              result += tint*tint*surround*(.007+.045*gloss)*(.71+.53*plate.g);
              result += (tint-.52)*(.094+.064*gloss)*face*foil*ink*(1.-ink);
              result += (tint-.56)*paper*(.068+.118*gloss);
          } else {
              result += rim*surround*(.004+.014*gloss)*(.43+plate.r);
              result += (rim-.56)*paper*(.024+.043*gloss);
          }
      }

      result = mix(result,ink*.52+iri*.56,mask.a*.83);
      if (uHasSerial > .5) {
          float plaque = interval(uv.x,.084,.416,.003)*interval(y - serialTop,-.006,.070,.003);
          result = mix(result, ink*(.97+.055*sheen),plaque);
      }

      return result;
  }

  vec3 foilPrint(vec2 uv) {
      vec3 base = texture2D(uCardTex,uv).rgb;
      vec3 ink = sRGBTransferEOTF(vec4(base,1.)).rgb;
      float luma = dot(base,vec3(.2126,.7152,.0722));
      vec3 V = normalize(cameraPosition-vWorldPos);
      vec2 view = vec2(dot(V,vWorldTangent),dot(V,vWorldBitangent));
      vec2 angle = vec2(uTiltY,-uTiltX)*.84 - view*.92;
      return uFinish == 1 && uOriginalFrame != 0
          ? originalFoil(uv,ink,luma,angle)
          : fullFoil(uv,base,ink,luma,angle,V,view);
  }
`;

export const FOIL_FRAGMENT_SHADER = /* glsl */ `
  precision highp float;
  uniform float uWearLevel;
  uniform float uWearSeed;
  vec3 applyMenuCardWear(vec3 col, vec2 uv);
  ${FOIL_PRINT_GLSL}
  ${PAPER}

  vec3 applyMenuCardWear(vec3 col, vec2 uv) {
      if (uWearLevel <= 0.001) return col;
      vec2 edgeDist = min(uv, 1.0 - uv) * vec2(1.0, 1.396);
      float minEdge = min(edgeDist.x, edgeDist.y);
      float cornerDist = length(edgeDist);
      vec2 seedOffset = vec2(fract(uWearSeed * 0.137), fract(uWearSeed * 0.293)) * 37.0;
      float chipNoise = vnoise(uv * 28.0 + seedOffset) * 0.65 + vnoise(uv * 76.0 - seedOffset) * 0.35;
      float edgeBand = (1.0 - smoothstep(0.0, 0.022 + uWearLevel * 0.032, minEdge)) * smoothstep(0.42 - uWearLevel * 0.22, 0.78, chipNoise);
      float cornerWear = (1.0 - smoothstep(0.0, 0.065 + uWearLevel * 0.055, cornerDist)) * (0.45 + 0.55 * chipNoise);
      float scuff = smoothstep(0.68 - uWearLevel * 0.18, 0.94, vnoise(uv * vec2(18.0, 52.0) + seedOffset * 0.7)) * uWearLevel * 0.18;
      float whitening = clamp((edgeBand * 0.65 + cornerWear * 0.55) * uWearLevel + scuff, 0.0, 0.72);
      // Linear-space paper core matching sRGB ~(0.76, 0.73, 0.67) for foil & nonfoil parity.
      vec3 paperCore = vec3(0.54, 0.49, 0.41);
      return mix(col, paperCore, whitening);
  }

  void main() {
      if (uFinish == 0) {
          renderPaper();
          return;
      }
      vec3 col = applyMenuCardWear(foilPrint(vUv), vUv);
      gl_FragColor = vec4(col, 1.);
      #include <colorspace_fragment>
  }
`;
