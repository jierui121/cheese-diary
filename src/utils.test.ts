import { describe, expect, it } from 'vitest';
import { captureStatusLabel, confidenceLabel, defaultFuzzyTime, localDateString } from './utils';

describe('utils', () => {
  it('formats local date without UTC drift', () => {
    expect(localDateString(new Date(2026, 4, 28, 23, 30))).toBe('2026-05-28');
  });

  it('maps fuzzy time by local hour', () => {
    expect(defaultFuzzyTime(new Date(2026, 4, 28, 12))).toBe('中午');
    expect(defaultFuzzyTime(new Date(2026, 4, 28, 20))).toBe('晚上');
  });

  it('renders status and confidence labels', () => {
    expect(captureStatusLabel('pending_config')).toBe('待配置模型');
    expect(confidenceLabel(0.91)).toBe('91%');
  });
});
