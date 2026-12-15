import { upscaleBackdrop } from "./upscale-backdrop";

export type BackdropJob = {
  image: ImageBitmap;
  target: { width: number; height: number };
};

self.onmessage = ({ data }: MessageEvent<BackdropJob>) => {
  const result = upscaleBackdrop(data.image, data.target);
  data.image.close();
  self.postMessage(result, { transfer: result ? [result] : [] });
};
