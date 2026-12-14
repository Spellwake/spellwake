import * as THREE from "three";

/** One recessed sleeve in the mat. Its translucent floor leaves the weave visible. */
export function createExileMarker(geometry: THREE.PlaneGeometry) {
  const material = new THREE.ShaderMaterial({
    uniforms: { hover: { value: 0 } },
    transparent: true,
    depthWrite: false,
    vertexShader: `
      varying vec2 point;
      void main() {
        point = uv - 0.5;
        gl_Position = projectionMatrix * modelViewMatrix * vec4(position, 1.0);
      }
    `,
    fragmentShader: `
      varying vec2 point;
      uniform float hover;
      float card(vec2 p) {
        vec2 q = abs(p * vec2(1.0, 1.39)) - vec2(0.415, 0.594);
        return length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - 0.042;
      }
      void main() {
        float d = card(point);
        float pixel = max(fwidth(d), 0.009);
        float mask = 1.0 - smoothstep(-pixel, pixel, d);
        float edge = smoothstep(-1.65 * pixel, -0.2 * pixel, d);
        // Light comes from the upper left, casting the inner shadow down and right.
        float shadow = smoothstep(-0.19, -0.012, card(point + vec2(-0.045, 0.052)));
        float light = clamp(0.48 + point.x * 0.32 - point.y * 0.66, 0.0, 1.0);
        vec3 lip = vec3(0.90, 0.76, 0.53) * (0.15 + 0.6 * light + 0.25 * hover);
        vec3 ink = vec3(0.002, 0.003, 0.005) * (1.0 - shadow);
        gl_FragColor = vec4(mix(ink, lip, edge), mask * mix(0.32 + 0.6 * shadow, 0.9, edge));
        #include <colorspace_fragment>
      }
    `,
  });
  const mesh = new THREE.Mesh(geometry, material);
  mesh.name = "Exile";
  return mesh;
}
