import { createRequire } from 'node:module';
import path from 'node:path';
import { pathToFileURL } from 'node:url';

const { reactCompMiscLocate } = createRequire(import.meta.url)('../../script-build/locate.js');

export async function resolve(specifier, context, nextResolve) {
  const kit = /^@wwf971\/react-comp-misc\/(mui|mobx)\/(.+)$/.exec(specifier);
  if (kit) return { url: pathToFileURL(path.join(reactCompMiscLocate(), kit[1], kit[2])).href, shortCircuit: true };
  return nextResolve(specifier, context);
}
