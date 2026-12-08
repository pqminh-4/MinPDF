/// <reference types="vite/client" />

declare module '*.mjs?url' {
  const src: string;
  export default src;
}

declare module 'fontkit' {
  export function create(buffer: Uint8Array, postscriptName?: string): unknown;
}

