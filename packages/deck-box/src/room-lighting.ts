import * as THREE from "three";
import { RoomEnvironment } from "three/addons/environments/RoomEnvironment.js";

/** Bake the same studio light field for the deck shelf and cube cases. */
export function bakeRoom(renderer: THREE.WebGLRenderer): THREE.WebGLRenderTarget {
  const pmrem = new THREE.PMREMGenerator(renderer);
  const room = new RoomEnvironment();
  try {
    return pmrem.fromScene(room);
  } finally {
    room.dispose();
    pmrem.dispose();
  }
}

export type RoomLight = {
  width: number;
  height: number;
  mapping: THREE.Texture["mapping"];
  pixels: Uint16Array;
};
