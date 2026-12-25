import { useEffect, useRef, useState } from 'react';
import { Mic, Square } from 'lucide-react';
import { onMicTest, startMicTest, stopMicTest } from '../lib/tauri';

/** Below this the microphone delivers nothing, not even the noise of the room. */
const DEAD_DBFS = -80;
/** Speech closer than an arm's length is well above this. */
const SPEECH_DBFS = -46;
/** Loud moments needed, so that one click on the desk does not count as a voice. */
const LOUD_MOMENTS = 4;

interface Result {
  heardMoments: number;
  loudest: number;
}

function verdict({ heardMoments, loudest }: Result, running: boolean): string {
  if (heardMoments >= LOUD_MOMENTS) return 'We hear you. This microphone works.';
  if (running) return 'Say something…';
  if (loudest < DEAD_DBFS) {
    return 'No sound at all. The microphone is muted, or Windows blocks it (Settings, Privacy, Microphone).';
  }
  return 'Very quiet. Move closer, or raise the input volume in Windows.';
}

export function MicTest({
  device,
  onError,
}: {
  device: string | null;
  onError: (message: string) => void;
}) {
  const [running, setRunning] = useState(false);
  const [name, setName] = useState('');
  const [level, setLevel] = useState(0);
  const [result, setResult] = useState<Result | null>(null);
  const active = useRef(false);

  useEffect(() => {
    let mounted = true;
    let unsubscribe = () => {};
    void onMicTest((next) => {
      if (!mounted) return;
      active.current = next.running;
      setRunning(next.running);
      // -60 dB is an empty bar, -10 dB a full one.
      setLevel(next.running ? Math.max(0, Math.min(1, (next.dbfs + 60) / 50)) : 0);
      if (!next.running) return;
      setResult((r) => ({
        heardMoments: (r?.heardMoments ?? 0) + (next.dbfs > SPEECH_DBFS ? 1 : 0),
        loudest: Math.max(r?.loudest ?? -120, next.dbfs),
      }));
    }).then((stop) => {
      if (mounted) unsubscribe = stop;
      else stop();
    });
    return () => {
      mounted = false;
      unsubscribe();
      // Leaving Settings must not leave the microphone on.
      if (active.current) void stopMicTest().catch(() => undefined);
    };
  }, []);

  useEffect(() => {
    if (active.current) void stopMicTest().catch(() => undefined);
    setResult(null);
  }, [device]);

  const toggle = async () => {
    if (running) return void stopMicTest().catch(() => undefined);
    setResult({ heardMoments: 0, loudest: -120 });
    try {
      active.current = true;
      setName(await startMicTest(device));
      setRunning(true);
    } catch (err) {
      active.current = false;
      setResult(null);
      onError(err instanceof Error ? err.message : String(err));
    }
  };

  const good = (result?.heardMoments ?? 0) >= LOUD_MOMENTS;
  return (
    <div className="mic-test">
      <button type="button" className="btn btn-sm" onClick={() => void toggle()}>
        {running ? <Square size={11} fill="currentColor" /> : <Mic size={13} />}
        {running ? 'Stop' : 'Test microphone'}
      </button>
      <div className="mic-test-meter" aria-hidden="true">
        <span style={{ transform: `scaleX(${level})` }} />
      </div>
      <p className={`setting-hint ${good ? 'is-good' : ''}`} role="status">
        {result
          ? `${name ? `${name}: ` : ''}${verdict(result, running)}`
          : 'Shows how loud you are. Nothing is saved or sent.'}
      </p>
    </div>
  );
}
