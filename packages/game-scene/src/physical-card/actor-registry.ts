import * as THREE from "three";
import type { TablePrint } from "@spellwake/booster-pack/table-foil";
import { CARD_THICKNESS_SCALE, type CardGeometryDetail } from "spellwake-renderer-benchmark/card-geometry";
import type { CardActorDiagnosticSnapshot } from "../card-diagnostics";
import {
  applyPoseToObject,
  cloneCardPose,
  copyCardPose,
  copyCardVelocity,
  createCardPose,
  createZeroVelocity,
  getSpaceRoot,
  reparentCardPreservingWorldPose,
  type CardCoordinateSpace,
  type CardPose,
  type CardPoseInput,
  type CardSpaceRoots,
  type CardVelocity,
} from "./coordinate-spaces";
import {
  DEFAULT_CARD_PHYSICAL_DIMENSIONS,
  PhysicalCardResourceManager,
  type ActorResourceBundle,
  type FaceSwapResult,
  type ResidentSleeveSpec,
} from "./resource-manager";

export type VisualCardId = string;
export type ActionHandle = string;
export type CardVisibility = "public" | "owner-only" | "hidden";
export type CardActiveFace = "front" | "back";
export type CardCornerTreatment = "standard" | "rounded" | "alpha" | "worn";

export interface CardPhysicalWearSpec {
  cardTier?: string | undefined;
  cardSeed?: number | undefined;
  sleeveTier?: string | undefined;
  sleeveSeed?: number | undefined;
}

export interface CardFallbackDescriptor {
  name: string;
  typeLine?: string | undefined;
  rulesText?: string | undefined;
  stats?: string | undefined;
}

export interface CardIdentityState {
  readonly visualId: VisualCardId;
  actionHandle: ActionHandle | null;
  rulesObjectId: string | null;
  ownerSeatId: string;
  controllerSeatId: string;
  visibility: CardVisibility;
  zone: string;
}

export interface CardAppearanceState {
  printingId: string | null;
  frontFaceUrl: string | null;
  backFaceUrl: string | null;
  activeFace: CardActiveFace;
  layout: string;
  finish: string;
  foilParams: TablePrint | null;
  frame: string | null;
  border: string | null;
  sleeveId: string | null;
  sleeveFinish: "matte" | "smooth";
  sleevePigmentHex?: number | undefined;
  bare?: boolean | undefined;
  physicalWear: CardPhysicalWearSpec | null;
  cornerTreatment: CardCornerTreatment;
  serialNumber: string | null;
  reconstructedArtwork: boolean;
  faceDownOverlayUrl: string | null;
  fallback: CardFallbackDescriptor | null;
}

export interface CardPhysicalDimensions {
  width: number;
  height: number;
  thickness: number;
}

export interface CardLayeringState {
  order: number;
  depthBias: number;
  renderOrder: number;
}

export interface CardPhysicalState {
  space: CardCoordinateSpace;
  pose: CardPose;
  velocity: CardVelocity;
  restingSpace: CardCoordinateSpace;
  restingPose: CardPose;
  destinationSpace: CardCoordinateSpace;
  destinationPose: CardPose;
  dimensions: CardPhysicalDimensions;
  layering: CardLayeringState;
}

export interface CardInteractionState {
  hovered: boolean;
  selected: boolean;
  inspected: boolean;
  held: boolean;
  targetable: boolean;
  targeted: boolean;
  playable: boolean;
  disabled: boolean;
  moving: boolean;
}

export interface CardRenderingResources {
  readonly root: THREE.Group;
  readonly actorInstanceId: number;
  readonly materialInstanceId: number;
  readonly faceMesh: THREE.Mesh;
  readonly backMesh: THREE.Mesh;
  readonly sleeveBackMesh: THREE.Mesh;
  readonly sleeveSeamMesh: THREE.Mesh;
  readonly sleeveFrontFilmMesh: THREE.Mesh;
  readonly stockMesh: THREE.Mesh;
  faceDownOverlayMesh: THREE.Mesh | null;
  readonly bundle: ActorResourceBundle;
  castShadow: boolean;
  receiveShadow: boolean;
  readonly interactionBounds: THREE.Box3;
}

export interface PhysicalCardActor {
  readonly identity: CardIdentityState;
  readonly appearance: CardAppearanceState;
  readonly physical: CardPhysicalState;
  readonly interaction: CardInteractionState;
  readonly rendering: CardRenderingResources;
  /** True while this actor is parked in the offscreen pool. */
  pooled: boolean;
  /** True once permanently retired and disposed. */
  retired: boolean;
}

export interface CreateCardActorInput {
  visualId: VisualCardId;
  actionHandle?: ActionHandle | null | undefined;
  rulesObjectId?: string | null | undefined;
  ownerSeatId: string;
  controllerSeatId?: string | undefined;
  visibility?: CardVisibility | undefined;
  zone?: string | undefined;
  space?: CardCoordinateSpace | undefined;
  pose?: CardPoseInput | undefined;
  dimensions?: Partial<CardPhysicalDimensions> | undefined;
  layering?: Partial<CardLayeringState> | undefined;
  appearance?: Partial<CardAppearanceState> | undefined;
  interaction?: Partial<CardInteractionState> | undefined;
  geometryDetail?: CardGeometryDetail | undefined;
  castShadow?: boolean | undefined;
  receiveShadow?: boolean | undefined;
}

export interface CardActorRegistryOptions {
  roots: CardSpaceRoots;
  resources: PhysicalCardResourceManager;
  /** Maximum offscreen pooled actor shells retained for fast reuse. Default 32. */
  maxPoolSize?: number | undefined;
}

export interface RetireActorOptions {
  /** Mark true when retiring across a concealed boundary (e.g., library shuffle) so no linkable identity survives. */
  breaksContinuity?: boolean | undefined;
}

export interface ActorRegistryMetrics {
  activeCount: number;
  pooledCount: number;
  createdCount: number;
  reusedFromPoolCount: number;
  pooledTransitions: number;
  retiredCount: number;
  handleRebinds: number;
  spaceTransfers: number;
}

const scratchBoundsRot = new THREE.Matrix4();

function defaultAppearance(patch?: Partial<CardAppearanceState>): CardAppearanceState {
  return {
    printingId: patch?.printingId ?? null,
    frontFaceUrl: patch?.frontFaceUrl ?? null,
    backFaceUrl: patch?.backFaceUrl ?? null,
    activeFace: patch?.activeFace ?? "front",
    layout: patch?.layout ?? "normal",
    finish: patch?.finish ?? "nonfoil",
    foilParams: patch?.foilParams ?? null,
    frame: patch?.frame ?? null,
    border: patch?.border ?? null,
    sleeveId: patch?.sleeveId ?? null,
    sleeveFinish: patch?.sleeveFinish ?? "matte",
    sleevePigmentHex: patch?.sleevePigmentHex,
    bare: patch?.bare,
    physicalWear: patch?.physicalWear ?? null,
    cornerTreatment: patch?.cornerTreatment ?? "standard",
    serialNumber: patch?.serialNumber ?? null,
    reconstructedArtwork: patch?.reconstructedArtwork ?? false,
    faceDownOverlayUrl: patch?.faceDownOverlayUrl ?? null,
    fallback: patch?.fallback ?? null,
  };
}

function defaultInteraction(patch?: Partial<CardInteractionState>): CardInteractionState {
  return {
    hovered: patch?.hovered ?? false,
    selected: patch?.selected ?? false,
    inspected: patch?.inspected ?? false,
    held: patch?.held ?? false,
    targetable: patch?.targetable ?? false,
    targeted: patch?.targeted ?? false,
    playable: patch?.playable ?? false,
    disabled: patch?.disabled ?? false,
    moving: patch?.moving ?? false,
  };
}

function sleeveSpecFromAppearance(appearance: CardAppearanceState): ResidentSleeveSpec {
  return {
    sleeveId: appearance.sleeveId,
    sleeveFinish: appearance.sleeveFinish,
    pigmentHex: appearance.sleevePigmentHex,
    bare: appearance.bare,
  };
}

function activeFaceKeyForAppearance(appearance: CardAppearanceState): {
  faceKey: string;
  url: string | null;
} {
  const url =
    appearance.activeFace === "back" && appearance.backFaceUrl
      ? appearance.backFaceUrl
      : appearance.frontFaceUrl;
  const faceKey = [
    appearance.printingId ?? "",
    appearance.activeFace,
    url ?? "",
    appearance.finish,
    appearance.foilParams?.finish ?? "",
    appearance.reconstructedArtwork ? "reconstructed" : "scan",
  ].join("|");
  return { faceKey, url };
}

/**
 * Single source of truth for all active and pooled physical card actors.
 *
 * Enforces the core continuity rule: one visible physical card has one
 * persistent `THREE.Group`, monotonic `actorInstanceId`, and `materialInstanceId`
 * across handle rotations, coordinate-space transfers, inspection, dragging,
 * casting, stack, and resolution.
 */
export class CardActorRegistry {
  private readonly roots: CardSpaceRoots;
  private readonly resources: PhysicalCardResourceManager;
  private readonly maxPoolSize: number;

  private readonly activeByVisualId = new Map<VisualCardId, PhysicalCardActor>();
  private readonly visualIdByActionHandle = new Map<ActionHandle, VisualCardId>();
  private readonly pool: PhysicalCardActor[] = [];

  private nextActorInstanceId = 0;
  private disposed = false;

  private metrics: ActorRegistryMetrics = {
    activeCount: 0,
    pooledCount: 0,
    createdCount: 0,
    reusedFromPoolCount: 0,
    pooledTransitions: 0,
    retiredCount: 0,
    handleRebinds: 0,
    spaceTransfers: 0,
  };

  constructor(options: CardActorRegistryOptions) {
    this.roots = options.roots;
    this.resources = options.resources;
    this.maxPoolSize = Math.max(0, options.maxPoolSize ?? 32);
  }

  getByVisualId(visualId: VisualCardId): PhysicalCardActor | undefined {
    return this.activeByVisualId.get(visualId);
  }

  getByActionHandle(actionHandle: ActionHandle): PhysicalCardActor | undefined {
    const visualId = this.visualIdByActionHandle.get(actionHandle);
    if (!visualId) return undefined;
    return this.activeByVisualId.get(visualId);
  }

  hasVisualId(visualId: VisualCardId): boolean {
    return this.activeByVisualId.has(visualId);
  }

  listActive(): PhysicalCardActor[] {
    return Array.from(this.activeByVisualId.values());
  }

  listPooled(): readonly PhysicalCardActor[] {
    return this.pool;
  }

  /**
   * Acquire an active persistent card actor by `VisualCardId`.
   * - If an active actor already exists for `visualId`, updates its handle/metadata
   *   in place without recreating the actor or its `THREE.Group`.
   * - Otherwise reuses a pooled shell if available, or allocates a new actor.
   */
  acquireActor(input: CreateCardActorInput): PhysicalCardActor {
    if (this.disposed) {
      throw new Error("CardActorRegistry has already been disposed");
    }

    const existing = this.activeByVisualId.get(input.visualId);
    if (existing) {
      if (input.actionHandle !== undefined) {
        this.rebindActionHandle(input.visualId, input.actionHandle);
      }
      if (input.controllerSeatId !== undefined) {
        existing.identity.controllerSeatId = input.controllerSeatId;
      }
      if (input.visibility !== undefined) {
        existing.identity.visibility = input.visibility;
        this.syncFaceVisibility(existing);
      }
      if (input.zone !== undefined) {
        existing.identity.zone = input.zone;
      }
      if (input.layering) {
        if (input.layering.order !== undefined) existing.physical.layering.order = input.layering.order;
        if (input.layering.depthBias !== undefined) existing.physical.layering.depthBias = input.layering.depthBias;
        if (input.layering.renderOrder !== undefined) {
          existing.physical.layering.renderOrder = input.layering.renderOrder;
          existing.rendering.root.renderOrder = input.layering.renderOrder;
        }
      }
      if (input.appearance) {
        void this.updateAppearance(input.visualId, input.appearance);
      }
      if (input.interaction) {
        this.updateInteraction(input.visualId, input.interaction);
      }
      return existing;
    }

    const space = input.space ?? "world";
    const pose = createCardPose(input.pose);
    const appearance = defaultAppearance(input.appearance);
    const interaction = defaultInteraction(input.interaction);
    const detail = input.geometryDetail ?? "table";
    const wantsCardWear = Boolean(appearance.physicalWear?.cardTier);

    let actor = this.popMatchingPooledActor(detail, wantsCardWear);
    if (actor) {
      this.metrics.reusedFromPoolCount += 1;
      actor.pooled = false;
      actor.retired = false;
      // Re-assign readonly identity record cleanly for the new logical card.
      (actor as { identity: CardIdentityState }).identity = {
        visualId: input.visualId,
        actionHandle: input.actionHandle ?? null,
        rulesObjectId: input.rulesObjectId ?? null,
        ownerSeatId: input.ownerSeatId,
        controllerSeatId: input.controllerSeatId ?? input.ownerSeatId,
        visibility: input.visibility ?? "public",
        zone: input.zone ?? "battlefield",
      };
      Object.assign(actor.appearance, appearance);
      Object.assign(actor.interaction, interaction);
      actor.physical.space = space;
      copyCardPose(actor.physical.pose, pose);
      copyCardVelocity(actor.physical.velocity, createZeroVelocity());
      actor.physical.restingSpace = space;
      copyCardPose(actor.physical.restingPose, pose);
      actor.physical.destinationSpace = space;
      copyCardPose(actor.physical.destinationPose, pose);
      actor.physical.dimensions.width =
        input.dimensions?.width ?? DEFAULT_CARD_PHYSICAL_DIMENSIONS.width;
      actor.physical.dimensions.height =
        input.dimensions?.height ?? DEFAULT_CARD_PHYSICAL_DIMENSIONS.height;
      actor.physical.dimensions.thickness =
        input.dimensions?.thickness ?? DEFAULT_CARD_PHYSICAL_DIMENSIONS.thickness;
      actor.physical.layering.order = input.layering?.order ?? 0;
      actor.physical.layering.depthBias = input.layering?.depthBias ?? 0;
      actor.physical.layering.renderOrder = input.layering?.renderOrder ?? 0;

      this.resources.updateActorSleeve(
        actor.rendering.bundle,
        sleeveSpecFromAppearance(actor.appearance),
      );
      this.syncMeshMaterialsFromSleeve(actor);
    } else {
      actor = this.createFreshActor(input, space, pose, appearance, interaction, detail);
      this.metrics.createdCount += 1;
    }

    const rootParent = getSpaceRoot(this.roots, space);
    rootParent.add(actor.rendering.root);
    actor.rendering.root.name = `physical-card:${input.visualId}`;
    actor.rendering.root.visible = true;
    actor.rendering.root.renderOrder = actor.physical.layering.renderOrder;
    this.syncMeshMaterialsFromSleeve(actor);
    applyPoseToObject(actor.rendering.root, actor.physical.pose);
    actor.rendering.root.updateWorldMatrix(false, true);
    this.syncShadowAndBounds(actor, input.castShadow, input.receiveShadow);
    this.syncFaceVisibility(actor);

    this.activeByVisualId.set(input.visualId, actor);
    if (actor.identity.actionHandle) {
      this.visualIdByActionHandle.set(actor.identity.actionHandle, input.visualId);
    }
    this.syncCounts();

    // Trigger initial artwork/overlay bindings if URLs were supplied.
    if (appearance.frontFaceUrl || appearance.backFaceUrl) {
      void this.syncAppearanceResources(actor);
    }
    if (appearance.faceDownOverlayUrl) {
      void this.syncFaceDownOverlay(actor);
    }

    return actor;
  }

  /**
   * Rotate the viewer-authorized action handle bound to a persistent visual card
   * WITHOUT recreating the actor, its `THREE.Group`, or its materials.
   */
  rebindActionHandle(
    visualId: VisualCardId,
    nextHandle: ActionHandle | null,
  ): PhysicalCardActor | undefined {
    const actor = this.activeByVisualId.get(visualId);
    if (!actor) return undefined;

    const prevHandle = actor.identity.actionHandle;
    if (prevHandle === nextHandle) return actor;

    if (prevHandle && this.visualIdByActionHandle.get(prevHandle) === visualId) {
      this.visualIdByActionHandle.delete(prevHandle);
    }
    actor.identity.actionHandle = nextHandle;
    if (nextHandle) {
      // If another actor somehow still held this handle, clear its stale handle reference.
      const prevOwnerVisualId = this.visualIdByActionHandle.get(nextHandle);
      if (prevOwnerVisualId && prevOwnerVisualId !== visualId) {
        const prevOwner = this.activeByVisualId.get(prevOwnerVisualId);
        if (prevOwner && prevOwner.identity.actionHandle === nextHandle) {
          prevOwner.identity.actionHandle = null;
        }
      }
      this.visualIdByActionHandle.set(nextHandle, visualId);
    }
    this.metrics.handleRebinds += 1;
    return actor;
  }

  /**
   * Update an actor's appearance (printing, active face, foil, sleeve, overlay)
   * while preserving persistent identity and zero stale faces.
   */
  async updateAppearance(
    visualId: VisualCardId,
    patch: Partial<CardAppearanceState>,
  ): Promise<FaceSwapResult | null> {
    const actor = this.activeByVisualId.get(visualId);
    if (!actor) return null;

    const prevSleeveId = actor.appearance.sleeveId;
    const prevSleeveFinish = actor.appearance.sleeveFinish;
    const prevBare = actor.appearance.bare;
    const prevPigment = actor.appearance.sleevePigmentHex;
    const prevOverlay = actor.appearance.faceDownOverlayUrl;

    Object.assign(actor.appearance, patch);

    if (
      prevSleeveId !== actor.appearance.sleeveId ||
      prevSleeveFinish !== actor.appearance.sleeveFinish ||
      prevBare !== actor.appearance.bare ||
      prevPigment !== actor.appearance.sleevePigmentHex
    ) {
      this.resources.updateActorSleeve(
        actor.rendering.bundle,
        sleeveSpecFromAppearance(actor.appearance),
      );
      this.syncMeshMaterialsFromSleeve(actor);
    }

    this.syncFaceVisibility(actor);

    if (prevOverlay !== actor.appearance.faceDownOverlayUrl) {
      await this.syncFaceDownOverlay(actor);
    }

    return this.syncAppearanceResources(actor);
  }

  /**
   * Update interaction state flags on an existing actor without rebuilding the scene.
   */
  updateInteraction(
    visualId: VisualCardId,
    patch: Partial<CardInteractionState>,
  ): PhysicalCardActor | undefined {
    const actor = this.activeByVisualId.get(visualId);
    if (!actor) return undefined;
    Object.assign(actor.interaction, patch);
    return actor;
  }

  /**
   * Set the resting pose and space for an actor (where it returns after hover, inspect, or cancel).
   */
  setRestingPose(
    visualId: VisualCardId,
    space: CardCoordinateSpace,
    pose: CardPoseInput,
  ): PhysicalCardActor | undefined {
    const actor = this.activeByVisualId.get(visualId);
    if (!actor) return undefined;
    actor.physical.restingSpace = space;
    copyCardPose(actor.physical.restingPose, createCardPose(pose));
    return actor;
  }

  /**
   * Transfer an active actor between `"world"`, `"camera"`, and `"foreground"` spaces
   * while preserving its exact visible world-space transformation matrix and velocity.
   */
  transferSpace(
    visualId: VisualCardId,
    toSpace: CardCoordinateSpace,
  ): PhysicalCardActor | undefined {
    const actor = this.activeByVisualId.get(visualId);
    if (!actor) return undefined;
    if (actor.physical.space === toSpace) return actor;

    applyPoseToObject(actor.rendering.root, actor.physical.pose);
    const transferred = reparentCardPreservingWorldPose(
      actor.rendering.root,
      actor.physical.space,
      toSpace,
      this.roots,
      actor.physical.velocity,
    );
    actor.physical.space = toSpace;
    copyCardPose(actor.physical.pose, transferred.pose);
    copyCardVelocity(actor.physical.velocity, transferred.velocity);
    this.updateInteractionBounds(actor);
    this.metrics.spaceTransfers += 1;
    return actor;
  }

  /**
   * Synchronize `actor.rendering.root` transform, child world matrices, and `interactionBounds`
   * from `actor.physical.pose`.
   */
  syncActorTransform(actor: PhysicalCardActor): void {
    applyPoseToObject(actor.rendering.root, actor.physical.pose);
    actor.rendering.root.renderOrder = actor.physical.layering.renderOrder;
    actor.rendering.root.updateWorldMatrix(false, true);
    this.updateInteractionBounds(actor);
  }

  /**
   * Park an offscreen/collapsed card actor in the pool, releasing dynamic face,
   * foil, and face-down overlay resources so nothing leaks or lingers stale.
   */
  poolActor(visualId: VisualCardId): boolean {
    const actor = this.activeByVisualId.get(visualId);
    if (!actor) return false;

    this.detachActiveIndex(actor);
    actor.rendering.root.visible = false;
    actor.rendering.root.removeFromParent();
    this.detachOverlayMesh(actor);
    this.resources.resetActorForPool(actor.rendering.bundle);
    actor.appearance.frontFaceUrl = null;
    actor.appearance.backFaceUrl = null;
    actor.appearance.faceDownOverlayUrl = null;
    actor.appearance.foilParams = null;
    Object.assign(actor.interaction, defaultInteraction());

    if (this.pool.length >= this.maxPoolSize) {
      actor.retired = true;
      this.resources.disposeActorResources(actor.rendering.bundle);
      this.metrics.retiredCount += 1;
    } else {
      actor.pooled = true;
      this.pool.push(actor);
      this.metrics.pooledTransitions += 1;
    }

    this.syncCounts();
    return true;
  }

  /**
   * Permanently retire and dispose an actor (e.g., on `breaksContinuity` concealed transitions).
   * Guarantees zero leaked materials, geometries, textures, or linkable handles.
   */
  retireActor(visualId: VisualCardId, _options?: RetireActorOptions): boolean {
    const actor = this.activeByVisualId.get(visualId);
    if (!actor) return false;

    this.detachActiveIndex(actor);
    actor.rendering.root.visible = false;
    actor.rendering.root.removeFromParent();
    this.detachOverlayMesh(actor);
    actor.retired = true;
    actor.pooled = false;
    this.resources.disposeActorResources(actor.rendering.bundle);
    this.metrics.retiredCount += 1;
    this.syncCounts();
    return true;
  }

  getMetrics(): ActorRegistryMetrics {
    this.syncCounts();
    return { ...this.metrics };
  }

  /**
   * Export actor diagnostics compatible with `CardActorDiagnosticSnapshot`.
   */
  getDiagnosticActorSnapshots(): CardActorDiagnosticSnapshot[] {
    const result: CardActorDiagnosticSnapshot[] = [];
    for (const actor of this.activeByVisualId.values()) {
      const zone: CardActorDiagnosticSnapshot["zone"] =
        actor.identity.zone === "hand"
          ? "hand"
          : actor.identity.zone === "graveyard" ||
              actor.identity.zone === "exile" ||
              actor.identity.zone === "library"
            ? "pile"
            : "battlefield";
      result.push({
        key: actor.identity.actionHandle ?? actor.identity.visualId,
        actorInstanceId: actor.rendering.actorInstanceId,
        materialInstanceId: actor.rendering.materialInstanceId,
        zone,
        visible: actor.rendering.root.visible,
        raised: actor.interaction.hovered || actor.interaction.inspected || actor.interaction.held,
        faceDown: actor.identity.visibility === "hidden",
        visualIdentity: actor.identity.visualId,
        faceSourceKey: actor.rendering.bundle.faceSourceKey,
        surfaceId: actor.rendering.bundle.sleeveKey,
        hasFoilLease: actor.rendering.bundle.hasFoilLease,
        hasFaceDownOverlayMaterial:
          actor.rendering.bundle.faceDownOverlayMaterial !== null,
        position: {
          x: actor.physical.pose.position.x,
          y: actor.physical.pose.position.y,
          z: actor.physical.pose.position.z,
        },
        scale: actor.physical.pose.scale.x,
      });
    }
    return result;
  }

  dispose(): void {
    if (this.disposed) return;
    this.disposed = true;

    for (const visualId of Array.from(this.activeByVisualId.keys())) {
      this.retireActor(visualId);
    }
    while (this.pool.length > 0) {
      const pooled = this.pool.pop()!;
      pooled.retired = true;
      pooled.pooled = false;
      this.detachOverlayMesh(pooled);
      this.resources.disposeActorResources(pooled.rendering.bundle);
      this.metrics.retiredCount += 1;
    }
    this.syncCounts();
  }

  private createFreshActor(
    input: CreateCardActorInput,
    space: CardCoordinateSpace,
    pose: CardPose,
    appearance: CardAppearanceState,
    interaction: CardInteractionState,
    detail: CardGeometryDetail,
  ): PhysicalCardActor {
    const bundle = this.resources.allocateActorResources({
      detail,
      sleeve: sleeveSpecFromAppearance(appearance),
      hasCardWear: Boolean(appearance.physicalWear?.cardTier),
    });

    const root = new THREE.Group();
    const { geometries, sleeveMaterials } = bundle;

    const stockMesh = new THREE.Mesh(geometries.cardStock, sleeveMaterials.stock);
    const sleeveBackMesh = new THREE.Mesh(geometries.sleeveBack, sleeveMaterials.sleeveBack);
    const sleeveSeamMesh = new THREE.Mesh(geometries.sleeveSeam, sleeveMaterials.sleeveSeam);
    const sleeveFrontFilmMesh = new THREE.Mesh(
      geometries.sleeveFrontFilm,
      sleeveMaterials.sleeveFrontFilm,
    );
    const faceMesh = new THREE.Mesh(geometries.frontFace, bundle.faceMaterial);
    faceMesh.position.z = 0.0096 * CARD_THICKNESS_SCALE;
    const backMesh = new THREE.Mesh(geometries.backFace, bundle.backFaceMaterial);

    root.add(
      stockMesh,
      sleeveBackMesh,
      sleeveSeamMesh,
      faceMesh,
      backMesh,
      sleeveFrontFilmMesh,
    );

    const actorInstanceId = ++this.nextActorInstanceId;
    const dimensions: CardPhysicalDimensions = {
      width: input.dimensions?.width ?? DEFAULT_CARD_PHYSICAL_DIMENSIONS.width,
      height: input.dimensions?.height ?? DEFAULT_CARD_PHYSICAL_DIMENSIONS.height,
      thickness: input.dimensions?.thickness ?? DEFAULT_CARD_PHYSICAL_DIMENSIONS.thickness,
    };

    const actor: PhysicalCardActor = {
      identity: {
        visualId: input.visualId,
        actionHandle: input.actionHandle ?? null,
        rulesObjectId: input.rulesObjectId ?? null,
        ownerSeatId: input.ownerSeatId,
        controllerSeatId: input.controllerSeatId ?? input.ownerSeatId,
        visibility: input.visibility ?? "public",
        zone: input.zone ?? "battlefield",
      },
      appearance,
      physical: {
        space,
        pose: cloneCardPose(pose),
        velocity: createZeroVelocity(),
        restingSpace: space,
        restingPose: cloneCardPose(pose),
        destinationSpace: space,
        destinationPose: cloneCardPose(pose),
        dimensions,
        layering: {
          order: input.layering?.order ?? 0,
          depthBias: input.layering?.depthBias ?? 0,
          renderOrder: input.layering?.renderOrder ?? 0,
        },
      },
      interaction,
      rendering: {
        root,
        actorInstanceId,
        materialInstanceId: bundle.materialInstanceId,
        faceMesh,
        backMesh,
        sleeveBackMesh,
        sleeveSeamMesh,
        sleeveFrontFilmMesh,
        stockMesh,
        faceDownOverlayMesh: null,
        bundle,
        castShadow: input.castShadow ?? space === "world",
        receiveShadow: input.receiveShadow ?? space === "world",
        interactionBounds: new THREE.Box3(),
      },
      pooled: false,
      retired: false,
    };

    return actor;
  }

  private popMatchingPooledActor(
    detail: CardGeometryDetail,
    hasCardWear: boolean,
  ): PhysicalCardActor | undefined {
    const idx = this.pool.findIndex(
      (candidate) =>
        candidate.rendering.bundle.geometryDetail === detail &&
        candidate.rendering.bundle.hasCardWear === hasCardWear,
    );
    if (idx === -1) return undefined;
    const [picked] = this.pool.splice(idx, 1);
    return picked;
  }

  private syncMeshMaterialsFromSleeve(actor: PhysicalCardActor): void {
    const { sleeveMaterials } = actor.rendering.bundle;
    actor.rendering.stockMesh.material = sleeveMaterials.stock;
    actor.rendering.sleeveBackMesh.material = sleeveMaterials.sleeveBack;
    actor.rendering.sleeveSeamMesh.material = sleeveMaterials.sleeveSeam;
    actor.rendering.sleeveFrontFilmMesh.material = sleeveMaterials.sleeveFrontFilm;
    actor.rendering.sleeveSeamMesh.visible = !sleeveMaterials.bare;
    actor.rendering.sleeveFrontFilmMesh.visible = !sleeveMaterials.bare;
  }

  private syncFaceVisibility(actor: PhysicalCardActor): void {
    const hidden = actor.identity.visibility === "hidden";
    actor.rendering.faceMesh.visible = !hidden;
    actor.rendering.backMesh.visible =
      !hidden && Boolean(actor.appearance.backFaceUrl);
    if (actor.rendering.faceDownOverlayMesh) {
      actor.rendering.faceDownOverlayMesh.visible =
        hidden && Boolean(actor.appearance.faceDownOverlayUrl);
    }
  }

  private async syncAppearanceResources(
    actor: PhysicalCardActor,
  ): Promise<FaceSwapResult> {
    const { faceKey, url } = activeFaceKeyForAppearance(actor.appearance);
    const frontResult = await this.resources.swapActorFace(actor.rendering.bundle, {
      faceKey,
      url,
      print: actor.appearance.foilParams,
    });
    if (actor.retired || actor.pooled || frontResult.stale) {
      return frontResult;
    }
    if (actor.appearance.backFaceUrl !== actor.rendering.bundle.backFaceTextureKey) {
      await this.resources.swapActorBackFace(
        actor.rendering.bundle,
        actor.appearance.backFaceUrl,
      );
    }
    return frontResult;
  }

  private async syncFaceDownOverlay(actor: PhysicalCardActor): Promise<void> {
    const url = actor.appearance.faceDownOverlayUrl;
    if (!url) {
      this.detachOverlayMesh(actor);
      this.resources.clearActorFaceDownOverlay(actor.rendering.bundle);
      return;
    }

    const material = await this.resources.setActorFaceDownOverlay(
      actor.rendering.bundle,
      url,
    );
    if (actor.retired || actor.pooled) {
      this.detachOverlayMesh(actor);
      return;
    }
    // Stale async completion for an outdated overlay URL must never clobber a newer active overlay.
    if (actor.appearance.faceDownOverlayUrl !== url) {
      return;
    }
    if (!material) {
      if (actor.rendering.bundle.faceDownOverlayMaterial === null) {
        this.detachOverlayMesh(actor);
      }
      return;
    }

    if (!actor.rendering.faceDownOverlayMesh) {
      const mesh = new THREE.Mesh(
        actor.rendering.bundle.geometries.faceDownOverlay,
        material,
      );
      mesh.renderOrder = 4;
      actor.rendering.root.add(mesh);
      actor.rendering.faceDownOverlayMesh = mesh;
    } else {
      actor.rendering.faceDownOverlayMesh.material = material;
    }
    actor.rendering.faceDownOverlayMesh.visible =
      actor.identity.visibility === "hidden";
  }

  private detachOverlayMesh(actor: PhysicalCardActor): void {
    if (actor.rendering.faceDownOverlayMesh) {
      actor.rendering.faceDownOverlayMesh.removeFromParent();
      actor.rendering.faceDownOverlayMesh = null;
    }
  }

  private syncShadowAndBounds(
    actor: PhysicalCardActor,
    castShadow?: boolean | undefined,
    receiveShadow?: boolean | undefined,
  ): void {
    const cast = castShadow ?? actor.physical.space === "world";
    const receive = receiveShadow ?? actor.physical.space === "world";
    actor.rendering.castShadow = cast;
    actor.rendering.receiveShadow = receive;
    actor.rendering.stockMesh.castShadow = cast;
    actor.rendering.stockMesh.receiveShadow = receive;
    actor.rendering.sleeveBackMesh.castShadow = cast;
    actor.rendering.sleeveBackMesh.receiveShadow = receive;
    this.updateInteractionBounds(actor);
  }

  private updateInteractionBounds(actor: PhysicalCardActor): void {
    const { position, quaternion, scale } = actor.physical.pose;
    const { width, height, thickness } = actor.physical.dimensions;
    const hx = Math.abs(width * scale.x) * 0.5;
    const hy = Math.abs(height * scale.y) * 0.5;
    const hz = Math.max(0.01, Math.abs(thickness * scale.z) * 0.5);

    // Exact axis-aligned bounding box of the oriented card (respects table flat -PI/2 and tapped 90deg).
    scratchBoundsRot.makeRotationFromQuaternion(quaternion);
    const e = scratchBoundsRot.elements;
    const ex = Math.abs(e[0]!) * hx + Math.abs(e[4]!) * hy + Math.abs(e[8]!) * hz;
    const ey = Math.abs(e[1]!) * hx + Math.abs(e[5]!) * hy + Math.abs(e[9]!) * hz;
    const ez = Math.abs(e[2]!) * hx + Math.abs(e[6]!) * hy + Math.abs(e[10]!) * hz;

    actor.rendering.interactionBounds.min.set(
      position.x - ex,
      position.y - ey,
      position.z - ez,
    );
    actor.rendering.interactionBounds.max.set(
      position.x + ex,
      position.y + ey,
      position.z + ez,
    );
  }

  private detachActiveIndex(actor: PhysicalCardActor): void {
    this.activeByVisualId.delete(actor.identity.visualId);
    const handle = actor.identity.actionHandle;
    if (handle && this.visualIdByActionHandle.get(handle) === actor.identity.visualId) {
      this.visualIdByActionHandle.delete(handle);
    }
  }

  private syncCounts(): void {
    this.metrics.activeCount = this.activeByVisualId.size;
    this.metrics.pooledCount = this.pool.length;
  }
}
