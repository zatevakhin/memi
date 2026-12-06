import { describe, expect, it } from 'vitest';
import { bytes } from './ui';

describe('bytes', () => {
  it.each([[0, '0 B'], [1023, '1023 B'], [1024, '1.0 KiB'], [9703424, '9.3 MiB'], [3 * 1024 ** 3, '3.0 GiB']])(
    'formats %d as %s', (value, text) => expect(bytes(value)).toBe(text),
  );
});
