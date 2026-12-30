import { describe, it, expect } from 'vitest';
import {
  modelCatalog,
  formatModelSize,
  parseSpeechModelKey,
  speechModelIdFromKey,
  DEFAULT_SPEECH_MODEL_KEY,
} from './modelCatalog';
import { DEFAULT_NOTES_MODEL, notesModelKey } from './notesModels';

describe('modelCatalog', () => {
  it('lists the speech model alongside the notes models', () => {
    const types = modelCatalog(null, false).map((m) => m.type);
    expect(types).toContain('Notes');
    expect(types).toContain('Speech');
  });

  it('names the speech model rather than describing its role', () => {
    const speech = modelCatalog(null, false).find((m) => m.type === 'Speech');
    expect(speech?.name).toBe('Parakeet TDT 0.6B v3');
  });

  it("derives a notes row's runtime from the model itself", () => {
    const gemma = modelCatalog(null, false).find(
      (m) => m.key === notesModelKey(DEFAULT_NOTES_MODEL),
    );
    expect(gemma?.runtime).toBe('local');
    expect(gemma?.name).toBe('Gemma 3 1B');
  });

  it('carries a notes model only on notes rows', () => {
    for (const row of modelCatalog(null, false)) {
      expect(Boolean(row.notesModel)).toBe(row.type === 'Notes');
    }
  });

  it('gives every row hover details naming the underlying model id', () => {
    const gemma = modelCatalog(null, false).find((m) => m.type === 'Notes');
    expect(gemma?.details).toContain('gemma-3-1b-it-qat-4bit');
    const speech = modelCatalog(null, false).find((m) => m.type === 'Speech');
    expect(speech?.details).toContain('parakeet-tdt-0.6b-v3');
  });

  it('gives every row a distinct key', () => {
    const keys = modelCatalog(null, false).map((m) => m.key);
    expect(new Set(keys).size).toBe(keys.length);
  });
});

describe('formatModelSize', () => {
  it('shows a dash when the size is not known', () => {
    expect(formatModelSize(null)).toBe('—');
  });

  it('rounds to whole megabytes', () => {
    expect(formatModelSize(750 * 1024 * 1024)).toBe('750 MB');
  });

  it('switches to gigabytes past a thousand megabytes', () => {
    expect(formatModelSize(2 * 1024 * 1024 * 1024)).toBe('2.0 GB');
  });

  it('shows a zero-byte model as 0 MB rather than a dash', () => {
    expect(formatModelSize(0)).toBe('0 MB');
  });
});

describe('parseSpeechModelKey', () => {
  it('keeps a key this build ships', () => {
    expect(parseSpeechModelKey(DEFAULT_SPEECH_MODEL_KEY)).toBe(DEFAULT_SPEECH_MODEL_KEY);
  });

  it('falls back to the default for anything else', () => {
    for (const raw of [undefined, null, 42, {}, 'speech:not-shipped']) {
      expect(parseSpeechModelKey(raw)).toBe(DEFAULT_SPEECH_MODEL_KEY);
    }
  });
});

describe('Qwen3-ASR speech model', () => {
  it('lists Qwen3-ASR as a second local speech model', () => {
    const speech = modelCatalog(null, false).filter((m) => m.type === 'Speech');
    expect(speech.map((m) => m.name)).toEqual([
      'Parakeet TDT 0.6B v3',
      'Qwen3-ASR 0.6B',
      'TinyASR (English, Russian, Ukrainian)',
    ]);
    const qwen = speech[1];
    expect(qwen.key).toBe('speech:qwen3-asr-0.6b-4bit');
    expect(qwen.speechModel).toBe('qwen3-asr-0.6b-4bit');
    expect(qwen.runtime).toBe('local');
    expect(qwen.details).toContain('Mandarin');
  });

  it('keeps an installed selection of Qwen3 and rejects unknown speech keys', () => {
    expect(parseSpeechModelKey('speech:qwen3-asr-0.6b-4bit')).toBe('speech:qwen3-asr-0.6b-4bit');
    expect(parseSpeechModelKey('speech:whisper-large-v3')).toBe(DEFAULT_SPEECH_MODEL_KEY);
    expect(speechModelIdFromKey('speech:qwen3-asr-0.6b-4bit')).toBe('qwen3-asr-0.6b-4bit');
    expect(speechModelIdFromKey('garbage')).toBe('parakeet-tdt-0.6b-v3');
  });
});

describe('TinyASR speech model', () => {
  it('lists TinyASR as the third local speech model', () => {
    const speech = modelCatalog(null, false).filter((m) => m.type === 'Speech');
    const tiny = speech[2];
    expect(tiny.name).toBe('TinyASR (English, Russian, Ukrainian)');
    expect(tiny.key).toBe('speech:tinyasr-en-ru-uk');
    expect(tiny.speechModel).toBe('tinyasr-en-ru-uk');
    expect(tiny.runtime).toBe('local');
    for (const word of ['English', 'Russian', 'Ukrainian', 'smaller', 'less accurate', 'Parakeet']) {
      expect(tiny.details).toContain(word);
    }
  });

  it('round-trips the TinyASR key and keeps Parakeet the default', () => {
    expect(parseSpeechModelKey('speech:tinyasr-en-ru-uk')).toBe('speech:tinyasr-en-ru-uk');
    expect(speechModelIdFromKey('speech:tinyasr-en-ru-uk')).toBe('tinyasr-en-ru-uk');
    expect(DEFAULT_SPEECH_MODEL_KEY).toBe('speech:parakeet-tdt-0.6b-v3');
  });
});

describe('the custom endpoint row', () => {
  it('appears after the three fixed remote providers', () => {
    const catalog = modelCatalog(null, false);
    const notesRows = catalog.filter((r) => r.type === 'Notes');
    expect(notesRows[notesRows.length - 1].notesModel).toEqual({ kind: 'custom' });
  });

  it('reads "Not configured" with no saved endpoint', () => {
    const catalog = modelCatalog(null, false);
    const row = catalog.find((r) => r.notesModel?.kind === 'custom')!;
    expect(row.details).toContain('Not configured');
  });

  it('names the configured model id once an endpoint is saved', () => {
    const catalog = modelCatalog({ baseUrl: 'http://10.0.1.20:8000/', modelId: 'Qwen2.5-72B' }, false);
    const row = catalog.find((r) => r.notesModel?.kind === 'custom')!;
    expect(row.details).toContain('Qwen2.5-72B');
    expect(row.name).toContain('Qwen2.5-72B');
  });

  it('is a remote-runtime row like the three fixed providers', () => {
    const catalog = modelCatalog(null, false);
    const row = catalog.find((r) => r.notesModel?.kind === 'custom')!;
    expect(row.runtime).toBe('remote');
  });

  it('carries whether a key is stored, for the edit form to read', () => {
    const withKey = modelCatalog({ baseUrl: 'http://h', modelId: 'm' }, true);
    const withoutKey = modelCatalog({ baseUrl: 'http://h', modelId: 'm' }, false);
    expect(withKey.find((r) => r.notesModel?.kind === 'custom')!.hasCustomKey).toBe(true);
    expect(withoutKey.find((r) => r.notesModel?.kind === 'custom')!.hasCustomKey).toBe(false);
  });
});
