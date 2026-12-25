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
