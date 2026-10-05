/**
 * Type definitions for the `wz-wasm` WebAssembly/Node bindings.
 *
 * Generated to match `crates/wz-wasm/src/lib.rs` by hand; kept in the repo so
 * TypeScript consumers get completion without a build step.
 *
 * Every call is synchronous and can block for a long time on a large archive.
 * In a browser, run them inside a worker.
 */

/** Value type of a node, matching the XML element names. */
export type NodeType =
  | 'property'
  | 'short'
  | 'int'
  | 'long'
  | 'float'
  | 'double'
  | 'boolean'
  | 'string'
  | 'vector'
  | 'convex'
  | 'canvas'
  | 'sound'
  | 'uol'
  | 'raw'
  | 'video';

/** One flattened node, as returned by {@link WzArchive.flattenImage}. */
export interface FlatNode {
  /** `/`-separated path, relative to the image root. */
  path: string;
  /** Node type. */
  type: NodeType;
  /** Rendered value. Absent on a pure container. */
  value?: string;
  /** Whether this node is a canvas, and therefore has PNG bytes available. */
  isCanvas: boolean;
}

export interface Options {
  /**
   * Verify image checksums before serialising.
   *
   * Catches corruption at the cost of a second pass over the image.
   * @default false
   */
  verifyChecksums?: boolean;
  /**
   * Prefix emitted asset paths with a `v###` folder, as the native dumper does
   * when the client version is known.
   * @default false
   */
  versionInFolder?: boolean;
}

/** A parsed WZ archive. The input bytes are copied into wasm memory. */
export class WzArchive {
  private constructor();

  /**
   * Parse an archive from bytes.
   *
   * The container type (`PKG1`, randomised `PKG2`, standalone `.img`, MS
   * bundle) is sniffed from the content, since an upload has no file name to
   * dispatch on.
   *
   * @param data - The archive bytes.
   * @param name - Label used in diagnostics and as the root node name.
   * @throws If the bytes are not a container this library understands.
   */
  static fromBytes(data: Uint8Array | ArrayBuffer, name?: string): WzArchive;

  /** Detected client version, or `undefined`. */
  readonly version?: number;
  /** Keystream name: `'None'`, `'BMS'`, `'KMS'` or `'GMS'`. */
  readonly encryption: string;
  /** Number of images in the archive. */
  readonly imageCount: number;
  /** Header label, e.g. `'PKG1 (v95)'`. */
  readonly headerLabel?: string;

  /** Image names, in archive order. */
  imageNames(): string[];

  /**
   * Flatten one image's node tree into records for building a viewer.
   *
   * Children are in declaration order, matching the XML output.
   *
   * @throws If the index is out of range or the image cannot be parsed.
   */
  flattenImage(imageIndex: number): FlatNode[];

  /**
   * Serialise one image to XML, byte-for-byte identical to the native dumper.
   *
   * @throws If the index is out of range or the image cannot be parsed.
   */
  imageXml(imageIndex: number, options?: Options): string;

  /**
   * Serialise one image to JSON, byte-for-byte identical to the native dumper.
   *
   * Unlike the original C# tool, this is a single well-formed JSON document
   * rather than a comma-separated stream.
   *
   * @throws If the index is out of range or the image cannot be parsed.
   */
  imageJson(imageIndex: number, options?: Options): string;

  /**
   * Decode one canvas and return PNG bytes.
   *
   * @param imageIndex - Index into the image list.
   * @param nodePath - Path relative to the image root, e.g. `'icon'` or
   *   `'nested/deep'`.
   * @param page - Frame of an animated canvas.
   * @throws If there is no node at `nodePath`, or it is not a canvas.
   */
  canvasPng(imageIndex: number, nodePath: string, page?: number): Uint8Array;

  /**
   * Extract one sound.
   *
   * @returns `[payload, extension]`, where `extension` is what the native
   *   dumper would name the file with, e.g. `'mp3'`. PCM is returned as a
   *   complete `.wav`; MP3 is returned as the bare payload.
   * @throws If there is no node at `nodePath`, or it is not a sound.
   */
  soundBytes(imageIndex: number, nodePath: string): [Uint8Array, string];

  /** Release the wasm-side buffers. The archive is unusable afterwards. */
  free(): void;
}

/** Version of the underlying `wz-core`. */
export function version(): string;