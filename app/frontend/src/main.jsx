import { createRoot } from 'react-dom/client';
import { configure } from 'mobx';
import '@fontsource-variable/geist';
import CssBaseline from '@mui/material/CssBaseline';
import { ThemeProvider } from '@mui/material/styles';
import { theme } from '@wwf971/react-comp-misc/mui/theme.js';
// what the components of the kit take from this app, given before anything is drawn
import './kit-host.js';
import { App } from './view/App.jsx';

configure({ enforceActions: 'never' });

createRoot(document.getElementById('root')).render(
  <ThemeProvider theme={theme}>
    <CssBaseline enableColorScheme />
    <App />
  </ThemeProvider>,
);
