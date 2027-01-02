import { WICK_ID, wickSubject, createWick, loadWick, wickVolume } from "./wick";

/** Only renderer bindings live here. Availability, ownership and pricing come from the catalogue. */
export interface PetSpec {
  readonly id: string;
  readonly action: string;
  /**
   * Idle scale and yaw correction for the tabletop rig, independent of its store pose.
   * heel is how far the model reaches behind its centre, in model units. The table
   * tips pets toward the lens, and this is what keeps that back edge out of the mat.
   */
  readonly table: { scale: number; yaw: number; turn: number; heel: number };
  readonly subject: typeof wickSubject;
  readonly load: (base: string) => Promise<{
    create: () => SeatPet;
    dispose: () => void;
  }>;
}

export interface SeatPet {
  readonly root: import("three").Group;
  readonly pick: import("three").Mesh;
  readonly tick: (time: number, reduced: boolean, offset: number) => boolean;
  readonly flare: (time: number) => void;
  readonly isFlaring: (time: number) => boolean;
  readonly dispose: () => void;
}

const pets: PetSpec[] = [
  {
    id: WICK_ID,
    table: { scale: 0.77, yaw: 0, turn: 0.14, heel: 0.58 },
    action: "Stoke Wick",
    subject: wickSubject,
    async load(base) {
      const volume = wickVolume(await loadWick(base));
      return {
        create() {
          const wick = createWick(volume, true);
          return {
            ...wick,
            tick: (time, reduced, offset) =>
              wick.tick(time, reduced, 0, 0, offset),
            isFlaring: wick.isFlaring,
          };
        },
        dispose: () => volume.dispose(),
      };
    },
  },
  {
    id: "e0000007-0002-4000-8000-000000000001",
    table: { scale: 0.92, yaw: 0.64, turn: 0.68, heel: 0.9 },
    action: "Make Cinder breathe fire",
    async subject(base, trigger, preview) {
      const { cinderSubject } = await import("./cinder");
      return cinderSubject(base, trigger, preview);
    },
    async load(base) {
      const { loadCinder } = await import("./cinder");
      return loadCinder(base);
    },
  },
  {
    id: "e0000007-0003-4000-8000-000000000001",
    table: { scale: 0.94, yaw: 0.29, turn: 0.38, heel: 1.38 },
    action: "Make Rattle fall apart",
    async subject(base, trigger, preview) {
      const { rattleSubject } = await import("./rattle");
      return rattleSubject(base, trigger, preview);
    },
    async load(base) {
      const { loadRattle } = await import("./rattle");
      return loadRattle(base);
    },
  },
  {
    id: "e0000007-0004-4000-8000-000000000001",
    table: { scale: 0.97, yaw: 0.41, turn: 0.34, heel: 1.12 },
    action: "Make Gilt flip a coin",
    async subject(base, trigger, preview) {
      const { giltSubject } = await import("./gilt");
      return giltSubject(base, trigger, preview);
    },
    async load(base) {
      const { loadGilt } = await import("./gilt");
      return loadGilt(base);
    },
  },
  {
    id: "e0000007-0005-4000-8000-000000000001",
    table: { scale: 1.18, yaw: 0.57, turn: 0.45, heel: 0.78 },
    action: "Make Thistle grow wildflowers",
    async subject(base, trigger, preview) {
      const { thistleSubject } = await import("./thistle");
      return thistleSubject(base, trigger, preview);
    },
    async load(base) {
      const { loadThistle } = await import("./thistle");
      return loadThistle(base);
    },
  },
  {
    id: "e0000007-0006-4000-8000-000000000001",
    table: { scale: 1.04, yaw: 0.2, turn: 0.16, heel: 0.52 },
    action: "Draw in Hollow’s disk",
    async subject(base, trigger, preview) {
      const { hollow } = await import("./hollow");
      return hollow.subject(base, trigger, preview);
    },
    async load(base) {
      const { hollow } = await import("./hollow");
      return hollow.load(base);
    },
  },
  {
    id: "e0000007-0007-4000-8000-000000000001",
    table: { scale: 1.15, yaw: 0.341, turn: 0.37, heel: 1.06 },
    action: "Have Bracken cast a spell",
    async subject(base, trigger, preview) {
      const { bracken } = await import("./bracken");
      return bracken.subject(base, trigger, preview);
    },
    async load(base) {
      const { bracken } = await import("./bracken");
      return bracken.load(base);
    },
  },
  {
    id: "e0000007-0008-4000-8000-000000000001",
    table: { scale: 1.08, yaw: 0.524, turn: 0.4, heel: 1.05 },
    action: "Make Opal wobble",
    async subject(base, trigger, preview) {
      const { opal } = await import("./opal");
      return opal.subject(base, trigger, preview);
    },
    async load(base) {
      const { opal } = await import("./opal");
      return opal.load(base);
    },
  },
  {
    id: "e0000007-0009-4000-8000-000000000001",
    table: { scale: 1.11, yaw: 0.187, turn: 0.27, heel: 0.52 },
    action: "Turn Vesper into stardust",
    async subject(base, trigger, preview) {
      const { vesper } = await import("./vesper");
      return vesper.subject(base, trigger, preview);
    },
    async load(base) {
      const { vesper } = await import("./vesper");
      return vesper.load(base);
    },
  },
  {
    id: "e0000007-000a-4000-8000-000000000001",
    table: { scale: 1.15, yaw: 0.36, turn: 0.32, heel: 0.7 },
    action: "Wind Tock until he rings",
    async subject(base, trigger, preview) {
      const { tock } = await import("./tock");
      return tock.subject(base, trigger, preview);
    },
    async load(base) {
      const { tock } = await import("./tock");
      return tock.load(base);
    },
  },
  {
    id: "e0000007-000b-4000-8000-000000000001",
    table: { scale: 1.1, yaw: 0.3, turn: 0.32, heel: 1.1 },
    action: "Make Ouro spin on his edge",
    async subject(base, trigger, preview) {
      const { ouro } = await import("./ouro");
      return ouro.subject(base, trigger, preview);
    },
    async load(base) {
      const { ouro } = await import("./ouro");
      return ouro.load(base);
    },
  },
  {
    id: "e0000007-000c-4000-8000-000000000001",
    table: { scale: 1.12, yaw: 0.26, turn: 0.28, heel: 0.9 },
    action: "Have Blot write a rune",
    async subject(base, trigger, preview) {
      const { blot } = await import("./blot");
      return blot.subject(base, trigger, preview);
    },
    async load(base) {
      const { blot } = await import("./blot");
      return blot.load(base);
    },
  },
];

export function petForId(id: string | undefined) {
  return pets.find((pet) => pet.id === id);
}
