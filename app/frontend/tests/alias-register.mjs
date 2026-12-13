// The names the page imports by (vite.config.mjs: resolve.alias), for a test run by node alone:
//   node --import ./frontend/tests/alias-register.mjs --test frontend/tests/*.test.mjs
import { register } from 'node:module';

register('./alias-hook.mjs', import.meta.url);
