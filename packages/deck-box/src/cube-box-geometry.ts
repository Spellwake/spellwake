import * as THREE from "three";

export type CubeBoxRig = {
  readonly root: THREE.Group;
  readonly lidPivot: THREE.Group;
  readonly leatherMaterials: readonly THREE.MeshStandardMaterial[];
  readonly trimMaterials: readonly THREE.MeshStandardMaterial[];
  readonly frontArtMaterial: THREE.MeshStandardMaterial;
  readonly frontLeatherOverlay: THREE.Mesh;
  readonly lidRestY: number;
};

/**
 * Builds a truly rounded 2D rectangle shape so all 4 corners in the XY plane
 * are smooth circular arcs before extrusion bevels round the Z edges as well.
 */
function createRoundedRectShape(
  width: number,
  height: number,
  radius: number,
): THREE.Shape {
  const hw = width / 2;
  const hh = height / 2;
  const r = Math.min(radius, hw * 0.45, hh * 0.45);
  const shape = new THREE.Shape();
  shape.moveTo(-hw + r, -hh);
  shape.lineTo(hw - r, -hh);
  shape.quadraticCurveTo(hw, -hh, hw, -hh + r);
  shape.lineTo(hw, hh - r);
  shape.quadraticCurveTo(hw, hh, hw - r, hh);
  shape.lineTo(-hw + r, hh);
  shape.quadraticCurveTo(-hw, hh, -hw, hh - r);
  shape.lineTo(-hw, -hh + r);
  shape.quadraticCurveTo(-hw, -hh, -hw + r, -hh);
  shape.closePath();
  return shape;
}

/**
 * Builds a plump, hand-wrapped leather block where ALL 12 edges and ALL 8
 * corners are smoothly rounded (no boxy 90° creases), with world-scale
 * box-projected UVs so pebbled leather normal/roughness maps tile seamlessly.
 */
function createRoundedLeatherBox(
  width: number,
  height: number,
  depth: number,
  bevelRadius: number,
  cornerRadius: number,
  bevelSegments = 6,
): THREE.BufferGeometry {
  const br = Math.min(bevelRadius, width * 0.2, height * 0.2, depth * 0.2);
  const innerW = Math.max(0.02, width - br * 2);
  const innerH = Math.max(0.02, height - br * 2);
  const innerD = Math.max(0.02, depth - br * 2);

  const shape = createRoundedRectShape(innerW, innerH, cornerRadius);
  const geometry = new THREE.ExtrudeGeometry(shape, {
    depth: innerD,
    bevelEnabled: true,
    bevelThickness: br,
    bevelSize: br,
    bevelSegments,
    curveSegments: 8,
  });

  geometry.center();
  applyBoxProjectedUVs(geometry, 1.45);
  geometry.computeVertexNormals();
  return geometry;
}

/**
 * Applies tri-planar box-projected UVs in world units so leather grain tiles
 * uniformly across front, side, top, and rounded bevels.
 */
function applyBoxProjectedUVs(
  geometry: THREE.BufferGeometry,
  uvScale: number,
): void {
  const pos = geometry.attributes.position;
  const norm = geometry.attributes.normal;
  if (!pos || !norm) return;

  const uvs = new Float32Array(pos.count * 2);
  for (let i = 0; i < pos.count; i++) {
    const x = pos.getX(i);
    const y = pos.getY(i);
    const z = pos.getZ(i);
    const ax = Math.abs(norm.getX(i));
    const ay = Math.abs(norm.getY(i));
    const az = Math.abs(norm.getZ(i));

    let u: number;
    let v: number;
    if (az >= ax && az >= ay) {
      u = x * uvScale;
      v = y * uvScale;
    } else if (ax >= ay && ax >= az) {
      u = z * uvScale;
      v = y * uvScale;
    } else {
      u = x * uvScale;
      v = z * uvScale;
    }
    uvs[i * 2] = u;
    uvs[i * 2 + 1] = v;
  }
  geometry.setAttribute("uv", new THREE.BufferAttribute(uvs, 2));
}

/**
 * Builds a rounded-corner front showcase plane with explicit top-left `(0, 0)`
 * glTF-style UVs (`flipY = false`) so card artwork sits flush inside the
 * stitched leather front flap, mirroring `DeckBox`.
 */
function createRoundedShowcasePlane(
  width: number,
  height: number,
  radius: number,
): THREE.ShapeGeometry {
  const shape = createRoundedRectShape(width, height, radius);
  const geo = new THREE.ShapeGeometry(shape, 8);
  const pos = geo.attributes.position;
  if (pos) {
    const uvs = new Float32Array(pos.count * 2);
    for (let i = 0; i < pos.count; i++) {
      const x = pos.getX(i);
      const y = pos.getY(i);
      uvs[i * 2] = (x + width / 2) / width;
      uvs[i * 2 + 1] = 1 - (y + height / 2) / height;
    }
    geo.setAttribute("uv", new THREE.BufferAttribute(uvs, 2));
  }
  return geo;
}

/**
 * Builds subtle dark saddle-stitching dashes inset along a rectangular face,
 * matching the tactile stitched leather border of Spellwake's Deck Boxes.
 */
function createStitchingPerimeter(
  width: number,
  height: number,
  stitchMaterial: THREE.Material,
): THREE.Group {
  const group = new THREE.Group();
  const dashGeoH = new THREE.BoxGeometry(0.032, 0.007, 0.006);
  const dashGeoV = new THREE.BoxGeometry(0.007, 0.032, 0.006);
  const step = 0.062;
  const inset = 0.04;

  const usableW = Math.max(0.1, width - inset * 2);
  const countX = Math.max(2, Math.floor(usableW / step));
  const startX = -((countX - 1) * step) / 2;
  for (let i = 0; i < countX; i++) {
    const x = startX + i * step;
    const topDash = new THREE.Mesh(dashGeoH, stitchMaterial);
    topDash.position.set(x, height / 2, 0);
    group.add(topDash);
    const botDash = new THREE.Mesh(dashGeoH, stitchMaterial);
    botDash.position.set(x, -height / 2, 0);
    group.add(botDash);
  }

  const usableH = Math.max(0.1, height - inset * 2);
  const countY = Math.max(2, Math.floor(usableH / step));
  const startY = -((countY - 1) * step) / 2;
  for (let i = 0; i < countY; i++) {
    const y = startY + i * step;
    const leftDash = new THREE.Mesh(dashGeoV, stitchMaterial);
    leftDash.position.set(-width / 2, y, 0);
    group.add(leftDash);
    const rightDash = new THREE.Mesh(dashGeoV, stitchMaterial);
    rightDash.position.set(width / 2, y, 0);
    group.add(rightDash);
  }

  return group;
}

/**
 * Builds the luxury leather Spellwake Arkhive Cube Case:
 * - Plump, all-edges-rounded pebbled obsidian leather (`2.36 × 1.38 × 1.24`)
 *   sharing the exact leather PBR grain, stitching, and restraint of `DeckBox`
 * - Clean wrap-around magnetic front lid flap with flush-inset card art or
 *   embossed 24k gold Spellwake mark directly on pebbled leather
 * - Quiet satin-brass magnetic clasp tab at the front seam
 * - Hinged hover peek revealing the dark velvet interior and sleeved cube cards
 */
export function buildLuxuryCubeBoxRig(
  initialTrimColor: THREE.Color,
): CubeBoxRig {
  const root = new THREE.Group();
  root.name = "SpellwakeCubeVault";

  // Rich charcoal-obsidian leather calibrated so pebbled grain reads clearly
  // under the exact DeckBox atelier lighting rig.
  const lidLeatherMaterial = new THREE.MeshStandardMaterial({
    name: "Cube_LidLeather",
    color: new THREE.Color(0x363b47),
    roughness: 0.78,
    metalness: 0.03,
  });

  const baseLeatherMaterial = new THREE.MeshStandardMaterial({
    name: "Cube_BaseLeather",
    color: new THREE.Color(0x2b303a),
    roughness: 0.82,
    metalness: 0.02,
  });

  const trimMaterial = new THREE.MeshStandardMaterial({
    name: "Cube_SatinBrass",
    color: initialTrimColor.clone(),
    metalness: 0.86,
    roughness: 0.28,
  });

  const velvetMaterial = new THREE.MeshStandardMaterial({
    name: "Cube_VelvetLiner",
    color: new THREE.Color(0x18151a),
    roughness: 0.96,
    metalness: 0.0,
  });

  const stitchMaterial = new THREE.MeshStandardMaterial({
    name: "Cube_Stitching",
    color: new THREE.Color(0x13161d),
    roughness: 0.9,
    metalness: 0.04,
  });

  const frontArtMaterial = new THREE.MeshStandardMaterial({
    name: "Cube_FrontShowcaseArt",
    color: new THREE.Color(0xffffff),
    roughness: 0.56,
    metalness: 0.04,
  });

  // --- LOWER OPEN-TOP LEATHER TRAY (grounded at y = 0) ---
  const baseGroup = new THREE.Group();
  baseGroup.name = "Base";
  root.add(baseGroup);

  // Lower solid body reaches y = 0.86 so when the hinged lid tilts open on
  // hover, the velvet rim and sleeved cube cards are cleanly revealed.
  const baseBody = new THREE.Mesh(
    createRoundedLeatherBox(2.26, 0.86, 1.14, 0.055, 0.085, 6),
    baseLeatherMaterial,
  );
  baseBody.position.set(0, 0.43, 0);
  baseBody.castShadow = true;
  baseBody.receiveShadow = true;
  baseGroup.add(baseBody);

  // Dark velvet tray liner recessed slightly inside the upper rim.
  const velvetTop = new THREE.Mesh(
    createRoundedLeatherBox(2.12, 0.16, 1.0, 0.018, 0.04, 3),
    velvetMaterial,
  );
  velvetTop.position.set(0, 0.82, 0);
  baseGroup.add(velvetTop);

  // Neatly arrayed sleeved Magic cards + 3 subtle brass-tipped cube dividers
  // standing proud inside the tray (hidden when lid is closed, revealed on hover).
  const cardStackGroup = new THREE.Group();
  cardStackGroup.name = "CubeCardsInterior";
  const cardSleeveMat = new THREE.MeshStandardMaterial({
    color: new THREE.Color(0x23202b),
    roughness: 0.58,
    metalness: 0.06,
  });
  const cardStockMat = new THREE.MeshStandardMaterial({
    color: new THREE.Color(0xd9d2c4),
    roughness: 0.68,
    metalness: 0.0,
  });
  const cardCount = 28;
  const spanX = 1.92;
  const cardGeo = new THREE.BoxGeometry(0.044, 0.38, 0.86);
  for (let i = 0; i < cardCount; i++) {
    const t = i / (cardCount - 1);
    const x = -spanX / 2 + t * spanX;
    const isDivider = i === 7 || i === 14 || i === 21;
    const mesh = new THREE.Mesh(
      cardGeo,
      isDivider ? trimMaterial : i % 2 === 0 ? cardSleeveMat : cardStockMat,
    );
    mesh.position.set(x, isDivider ? 0.99 : 0.94, 0);
    mesh.scale.set(isDivider ? 0.55 : 0.8, isDivider ? 1.12 : 1, 0.96);
    cardStackGroup.add(mesh);
  }
  baseGroup.add(cardStackGroup);

  // Subtle base stitching along the lower exposed base wall.
  const baseFrontStitch = createStitchingPerimeter(2.04, 0.22, stitchMaterial);
  baseFrontStitch.position.set(0, 0.22, 0.571);
  baseGroup.add(baseFrontStitch);

  const baseRightStitch = createStitchingPerimeter(0.92, 0.22, stitchMaterial);
  baseRightStitch.rotation.y = Math.PI / 2;
  baseRightStitch.position.set(1.131, 0.22, 0);
  baseGroup.add(baseRightStitch);

  // --- HINGED LUXURY LEATHER LID (pivots cleanly from rear top hinge) ---
  const lidPivot = new THREE.Group();
  lidPivot.name = "Lid";
  const lidRestY = 1.14;
  lidPivot.position.set(0, lidRestY, -0.58);
  root.add(lidPivot);

  // All lid parts live in lidPivot local space (offset by y = -lidRestY, z = +0.58).
  const lidContent = new THREE.Group();
  lidContent.position.set(0, -lidRestY, 0.58);
  lidPivot.add(lidContent);

  // Upper wrap-around pebbled leather lid cap (top + sides + back).
  const lidCap = new THREE.Mesh(
    createRoundedLeatherBox(2.38, 0.94, 1.24, 0.068, 0.095, 6),
    lidLeatherMaterial,
  );
  lidCap.position.set(0, 0.91, 0);
  lidCap.castShadow = true;
  lidCap.receiveShadow = true;
  lidContent.add(lidCap);

  // Slightly proud magnetic front flap pad (echoing DeckBox's iconic front flap).
  const frontFlapPad = new THREE.Mesh(
    createRoundedLeatherBox(2.26, 0.86, 0.06, 0.028, 0.075, 5),
    lidLeatherMaterial,
  );
  frontFlapPad.position.set(0, 0.88, 0.606);
  frontFlapPad.castShadow = true;
  frontFlapPad.receiveShadow = true;
  lidContent.add(frontFlapPad);

  // Full-front showcase plane covering the entire front leather flap right out
  // to the rounded bevel, with the saddle-stitching running cleanly on top of
  // the feathered perimeter (matching `DeckBox`'s full-flap artwork wrap).
  const frontArtPlate = new THREE.Mesh(
    createRoundedShowcasePlane(2.22, 0.82, 0.068),
    frontArtMaterial,
  );
  frontArtPlate.name = "FrontShowcaseArt";
  frontArtPlate.position.set(0, 0.88, 0.6375);
  lidContent.add(frontArtPlate);

  // Saddle-stitching around the front flap perimeter (sits over the feathered
  // art edge just like DeckBox), right wall, and top.
  const lidFrontStitch = createStitchingPerimeter(2.14, 0.74, stitchMaterial);
  lidFrontStitch.position.set(0, 0.88, 0.6405);
  lidContent.add(lidFrontStitch);

  const lidRightStitch = createStitchingPerimeter(1.02, 0.72, stitchMaterial);
  lidRightStitch.rotation.y = Math.PI / 2;
  lidRightStitch.position.set(1.191, 0.91, 0);
  lidContent.add(lidRightStitch);

  const lidTopStitch = createStitchingPerimeter(2.14, 1.0, stitchMaterial);
  lidTopStitch.rotation.x = Math.PI / 2;
  lidTopStitch.position.set(0, 1.381, 0);
  lidContent.add(lidTopStitch);

  // Quiet, low-profile satin-brass magnetic clasp tab centered at the front lip.
  const claspTab = new THREE.Mesh(
    createRoundedLeatherBox(0.32, 0.088, 0.044, 0.022, 0.036, 4),
    trimMaterial,
  );
  claspTab.position.set(0, 0.445, 0.618);
  claspTab.castShadow = true;
  lidContent.add(claspTab);

  return {
    root,
    lidPivot,
    leatherMaterials: [lidLeatherMaterial, baseLeatherMaterial],
    trimMaterials: [trimMaterial],
    frontArtMaterial,
    frontLeatherOverlay: frontArtPlate,
    lidRestY,
  };
}
