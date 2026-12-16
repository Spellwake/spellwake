// The game and the room loader share a single footprint, in world units.
export const MAT_DEPTH = 12.1;
// Leave a narrow strip of wood between opponents without resizing the table.
export const MAT_GAP = 0.42;
export const MAT_CENTER = (MAT_DEPTH + MAT_GAP) / 2;
// Two dice abreast plus clearance for their rotating corners.
export const THREE_SEAT_GAP = 2.34;
export const ROOM_SCALE = 41.8 / 29.75;
export const TABLE_DEPTH = 2 * (MAT_DEPTH + 2.3);
export const TABLE_LENGTH = 3 * 24.5 * ROOM_SCALE;
