import type * as THREE from "three";
import {
  CardActorRegistry,
  type CardActorRegistryOptions,
} from "./actor-registry";
import {
  createCardSpaceRig,
  type CardSpaceRig,
  type CreateCardSpaceRigOptions,
} from "./coordinate-spaces";
import { CardInteractionController } from "./interaction-controller";
import { CardMotionEngine } from "./motion-engine";
import {
  PhysicalCardResourceManager,
  type PhysicalCardResourceManagerOptions,
} from "./resource-manager";

export {
  applyPoseToObject,
  cloneCardPose,
  cloneCardVelocity,
  computeForegroundPlanePose,
  computeWorldMatrixForSpacePose,
  copyCardPose,
  copyCardVelocity,
  createCardPose,
  createCardSpaceRig,
  createZeroVelocity,
  getSpaceRoot,
  maxMatrixElementDelta,
  readPoseFromObject,
  reparentCardPreservingWorldPose,
  transferPoseBetweenSpaces,
  transferPoseWithMatrices,
  type CardCoordinateSpace,
  type CardPose,
  type CardPoseInput,
  type CardSpaceRig,
  type CardSpaceRoots,
  type CardVelocity,
  type CreateCardSpaceRigOptions,
  type MatrixTransferInput,
  type SpaceTransferOptions,
  type SpaceTransferResult,
} from "./coordinate-spaces";

export {
  DEFAULT_CARD_PHYSICAL_DIMENSIONS,
  PhysicalCardResourceManager,
  type ActorResourceBundle,
  type CardFoilBinderFn,
  type CardTextureLoaderFn,
  type FaceSwapRequest,
  type FaceSwapResult,
  type PhysicalCardResourceManagerOptions,
  type ResidentSleeveMaterialSet,
  type ResidentSleeveSpec,
  type ResourceManagerDiagnosticsSnapshot,
  type SharedCardGeometrySet,
} from "./resource-manager";

export {
  CardActorRegistry,
  type ActionHandle,
  type ActorRegistryMetrics,
  type CardActiveFace,
  type CardActorRegistryOptions,
  type CardAppearanceState,
  type CardCornerTreatment,
  type CardFallbackDescriptor,
  type CardIdentityState,
  type CardInteractionState,
  type CardLayeringState,
  type CardPhysicalDimensions,
  type CardPhysicalState,
  type CardPhysicalWearSpec,
  type CardRenderingResources,
  type CardVisibility,
  type CreateCardActorInput,
  type PhysicalCardActor,
  type RetireActorOptions,
  type VisualCardId,
} from "./actor-registry";

export {
  CARD_MOTION_PROFILES,
  CardMotionEngine,
  type CardMotionEngineOptions,
  type CardMotionProfile,
  type CardMotionProfileKey,
  type MoveActorOptions,
  type MovementContinuityMode,
  type MovementDestinationPlan,
  type MovementEndpointRef,
  type MovementLifecycleEvent,
  type MovementLifecycleImpactSeam,
  type MovementLifecycleListener,
  type MovementLifecycleMetadata,
  type MovementLifecyclePhase,
  type MovementLifecycleVelocitySnapshot,
  type MovementTransitionEvent,
  type MovementTransitionResolver,
} from "./motion-engine";

export {
  CardInteractionController,
  INPUT_PRIORITY_LEVELS,
  computePhysicalCardTilt,
  computePhysicalFlipPose,
  createCardDragGripState,
  normalizeCardPointer,
  resolveCardCursor,
  resolveInputPriority,
  updateCardDragGrip,
  type CardCursorKind,
  type CardCursorState,
  type CardDragGripState,
  type CardDragReleaseResult,
  type CardDragUpdateResult,
  type CardInputEventKind,
  type CardRectLike,
  type CardTiltMode,
  type CardTiltOptions,
  type InputArbitrationDecision,
  type InputArbitrationState,
  type InputPriorityLevel,
  type NormalizedCardPointer,
  type PhysicalCardTiltPose,
  type PhysicalFlipPose,
  type PointerTargetKind,
} from "./interaction-controller";

export {
  MAX_BATCH_DEPARTURE_VFX,
  MAX_BATCH_DEPARTURE_VOICES,
  MAX_DRAW_POLYPHONY,
  MAX_ENTER_POLYPHONY,
  MAX_STRIKE_POLYPHONY,
  MAX_TAP_POLYPHONY,
  MovementLifecycleFxCoordinator,
  type LifecycleAudioCue,
  type LifecycleAudioListener,
  type LifecycleCameraImpulseSink,
  type LifecycleFxConfig,
  type LifecycleFxSource,
  type LifecycleVfxSink,
  type MovementLifecycleFxOptions,
} from "./lifecycle-fx";

export interface PhysicalCardRuntimeOptions {
  scene: THREE.Scene;
  camera: THREE.Camera;
  spaces?: Omit<CreateCardSpaceRigOptions, "scene" | "camera"> | undefined;
  resources?: PhysicalCardResourceManagerOptions | undefined;
  maxPoolSize?: CardActorRegistryOptions["maxPoolSize"];
  reducedMotion?: boolean | undefined;
}

export interface PhysicalCardRuntime {
  readonly spaces: CardSpaceRig;
  readonly resources: PhysicalCardResourceManager;
  readonly registry: CardActorRegistry;
  readonly motion: CardMotionEngine;
  readonly interaction: CardInteractionController;
  step(dtSec: number): boolean;
  dispose(): void;
}

/**
 * Create a self-contained Shared Physical Card Runtime attached to one scene and camera.
 */
export function createPhysicalCardRuntime(
  options: PhysicalCardRuntimeOptions,
): PhysicalCardRuntime {
  const spaces = createCardSpaceRig({
    scene: options.scene,
    camera: options.camera,
    ...options.spaces,
  });
  const resources = new PhysicalCardResourceManager(options.resources);
  const registry = new CardActorRegistry({
    roots: spaces,
    resources,
    maxPoolSize: options.maxPoolSize,
  });
  const motion = new CardMotionEngine({
    registry,
    reducedMotion: options.reducedMotion,
  });
  const interaction = new CardInteractionController();

  return {
    spaces,
    resources,
    registry,
    motion,
    interaction,
    step(dtSec: number): boolean {
      spaces.updateMatrices();
      return motion.step(dtSec);
    },
    dispose(): void {
      motion.dispose();
      registry.dispose();
      resources.dispose();
      spaces.dispose();
      interaction.reset();
    },
  };
}
