// The browser's audio thread: soundDsp.ts between a <video> and the speakers (webSound.ts puts
// it there). Bundled by Vite into a file of its own (`?worker&url`), as audioWorklet.addModule
// needs; served from this site, so the page's CSP (script-src 'self') lets it in.
import { SoundDsp, UNTOUCHED, type SoundShape } from "./soundDsp";

// TypeScript has no types for this scope.
declare const sampleRate: number;
declare function registerProcessor(name: string, processor: unknown): void;
declare class AudioWorkletProcessor {
  readonly port: MessagePort;
}

class SoundProcessor extends AudioWorkletProcessor {
  private shape: SoundShape;
  private dsp: SoundDsp | null = null;

  constructor(options?: { processorOptions?: { shape?: SoundShape } }) {
    super();
    this.shape = options?.processorOptions?.shape ?? UNTOUCHED;
    this.port.onmessage = ({ data }) => (this.shape = data as SoundShape);
  }

  process([input]: Float32Array[][], [output]: Float32Array[][]) {
    // None while the film is paused: the last layout goes on, with silence.
    const channels = input.length || this.dsp?.channels || output.length;
    const folds = channels > 2 && output.length <= 2;
    if (this.dsp?.channels !== channels || this.dsp.folds !== folds)
      this.dsp = new SoundDsp(sampleRate, channels, folds, this.shape);
    this.dsp.ask(this.shape);
    this.dsp.process(input, output);
    return true;
  }
}

registerProcessor("tutio-sound", SoundProcessor);
