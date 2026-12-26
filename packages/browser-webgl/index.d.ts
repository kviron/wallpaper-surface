/** Host-approved immutable local raster. No path, URL, source discovery or script. */
export interface CheckedRaster { readonly id:string;readonly revision:number;readonly mime:"image/png"|"image/jpeg"|"image/webp";readonly width:number;readonly height:number;readonly blob:Blob; }
export interface SurfaceSize {serial:number;width:number;height:number;dpr:number;}
/** Complete display state, matching Rust FitOptions/ImageGrade integer domains.
 * setDisplay replaces the legacy constructor dim (no second grading pass). */
export interface DisplayOptions {
 readonly fit:Readonly<{mode:"cover"|"contain"|"stretch"|"native";anchor:Readonly<{horizontal:number;vertical:number}>;background:readonly [number,number,number,number]}>;
 readonly grade:Readonly<{brightness:number;contrast:number;saturation:number}>;
 /** Original source texels, clipped alpha-weighted square box. Omitted = 0. */
 readonly blurRadius?:number;
}
export interface SurfaceInput {canvas:HTMLCanvasElement;source:Readonly<CheckedRaster>;dim:number;signal:AbortSignal;onFrame:(size:SurfaceSize)=>void;onError:(error?:unknown)=>void;}
/** durationMs is a nonnegative safe integer; zero is a readiness cut. */
export type ImageTransition = Readonly<{durationMs:number;easing:"linear"|"smoothstep"}>;
export type ImageSourceReceipt = "presented"|"superseded"|"failed"|"disposed";
export interface ImageSurface {resize(size:SurfaceSize):void;setDisplay(options:DisplayOptions):void;setSource(source:Readonly<CheckedRaster>,transition:ImageTransition):Promise<ImageSourceReceipt>;setVisible(visible:boolean):void;dispose():void;}
export declare function createImageSurface(input:SurfaceInput):ImageSurface;
export declare const imageSurfaceFactory:Readonly<{apiVersion:1;create:typeof createImageSurface}>;

/** Host-approved immutable local VP8 WebM Blob. MIME is a declared format,
 * not a complete container/track validation. All video output is muted. */
export interface CheckedLocalVideo {readonly kind:"video";readonly id:string;readonly revision:number;readonly mime:"video/webm;codecs=vp8";readonly width:number;readonly height:number;readonly blob:Blob;}
/** A ceiling on new accepted video texture submissions, not decoder or physical FPS. */
export type PlaybackRate = Readonly<{mode:"source"}>|Readonly<{mode:"atMost";fps:number}>;
export interface VideoSurfaceInput {canvas:HTMLCanvasElement;source:Readonly<CheckedLocalVideo>;dim:number;mode?:"snapshot"|"direct";playback?:PlaybackRate;signal:AbortSignal;onFrame:(size:SurfaceSize)=>void;onError:(error?:unknown)=>void;}
export interface VideoSurface {resize(size:SurfaceSize):void;setDisplay(options:DisplayOptions):void;setPlayback(rate:PlaybackRate):void;setVisible(visible:boolean):void;dispose():void;}
export declare function createVideoSurface(input:VideoSurfaceInput):VideoSurface;
export declare const videoSurfaceFactory:Readonly<{apiVersion:1;create:typeof createVideoSurface}>;

/** Host-approved level-zero S3TC blocks, unorm, top-to-bottom rows. Whole 4x4 blocks only.
 * No embedded path, URL, decoder or arbitrary author script. Unsupported GPU => onError. */
export interface CheckedCompressedTexture {readonly kind:"compressed-texture";readonly id:string;readonly revision:number;readonly width:number;readonly height:number;readonly format:"bc1-rgba"|"bc2-rgba"|"bc3-rgba";readonly blocks:Blob;}
export interface CompressedTextureSurfaceInput {canvas:HTMLCanvasElement;source:Readonly<CheckedCompressedTexture>;dim:number;signal:AbortSignal;onFrame:(size:SurfaceSize)=>void;onError:(error?:unknown)=>void;}
export interface CompressedTextureSurface {resize(size:SurfaceSize):void;setDisplay(options:DisplayOptions):void;setVisible(visible:boolean):void;dispose():void;}
export declare function createCompressedTextureSurface(input:CompressedTextureSurfaceInput):CompressedTextureSurface;
/** Explicit host CPU-decoded tightly packed RGBA8, straight alpha, top-left rows. No image codec or network. */
export interface CheckedRgba8 {readonly kind:"rgba8";readonly id:string;readonly revision:number;readonly width:number;readonly height:number;readonly pixels:Blob;}
export interface RgbaSurfaceInput {canvas:HTMLCanvasElement;source:Readonly<CheckedRgba8>;dim:number;signal:AbortSignal;onFrame:(size:SurfaceSize)=>void;onError:(error?:unknown)=>void;}
export declare function createRgbaSurface(input:RgbaSurfaceInput):CompressedTextureSurface;
/** Trusted local CPU frames; host transfers exclusive ownership through release.
 * This is not a GPU-sharing or external transport API. */
export interface FrameStreamSource {readonly id:string;readonly revision:number;}
export interface FrameStreamPermit {readonly source:FrameStreamSource;readonly size:Readonly<SurfaceSize>;}
export type FrameStreamStatus="presented"|"superseded"|"stale"|"hidden"|"disposed"|"failed";
export interface FrameStreamReceipt {readonly status:FrameStreamStatus;readonly first:boolean;readonly source?:FrameStreamSource;readonly size?:Readonly<SurfaceSize>;readonly sequence:number;}
export interface OwnedRgbaFrame {readonly sequence:number;readonly pixels:Uint8Array;readonly release:(receipt:FrameStreamReceipt)=>void;}
export interface FrameStreamInput {canvas:HTMLCanvasElement;signal:AbortSignal;maxFrameBytes:number;onFrame:(receipt:FrameStreamReceipt)=>void;onError:(error:unknown)=>void;}
export interface FrameStreamSurface {beginSource(source:FrameStreamSource):boolean;resize(size:SurfaceSize):boolean;setVisible(value:boolean):void;setDisplay(value:DisplayOptions):void;currentPermit():FrameStreamPermit|undefined;offerFrame(permit:FrameStreamPermit|undefined,frame:OwnedRgbaFrame):Promise<FrameStreamReceipt>;dispose():void;}
export declare function createFrameStreamSurface(input:FrameStreamInput):FrameStreamSurface;
