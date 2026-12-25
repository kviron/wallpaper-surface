/** Host-approved immutable local raster. No path, URL, source discovery or script. */
export interface CheckedRaster { readonly id:string;readonly revision:number;readonly mime:"image/png"|"image/jpeg"|"image/webp";readonly width:number;readonly height:number;readonly blob:Blob; }
export interface SurfaceSize {serial:number;width:number;height:number;dpr:number;}
export interface SurfaceInput {canvas:HTMLCanvasElement;source:Readonly<CheckedRaster>;dim:number;signal:AbortSignal;onFrame:(size:SurfaceSize)=>void;onError:(error?:unknown)=>void;}
export interface ImageSurface {resize(size:SurfaceSize):void;setVisible(visible:boolean):void;dispose():void;}
export declare function createImageSurface(input:SurfaceInput):ImageSurface;
export declare const imageSurfaceFactory:Readonly<{apiVersion:1;create:typeof createImageSurface}>;
