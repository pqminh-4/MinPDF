/// <reference types="vite/client" />

declare module '*.mjs?url' {
  const src: string;
  export default src;
}

declare module 'fontkit' {
  export function create(buffer: Uint8Array, postscriptName?: string): unknown;
}

declare module '*release-github.mjs' {
  export function buildLatestJson(opts: {
    version: string;
    notes?: string;
    pubDate?: string;
    signature: string;
    repo?: string;
    installerFileName?: string;
  }): {
    version: string;
    notes: string;
    pub_date: string;
    platforms: {
      'windows-x86_64': {
        signature: string;
        url: string;
      };
    };
  };
}

