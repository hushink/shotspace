import { Box, ChakraProvider, Flex } from '@chakra-ui/react';
import { useEffect } from 'react';
import { AppProvider } from './app/AppContext';
import { isDesktop } from './app/backend';
import { KeygenRouter } from './app/KeygenRouter';
import { TopBar } from './components/layout/TopBar';
import { ToastStack } from './components/ui/Primitives';
import { AppDialogs } from './features/dialogs/DeleteDialogs';
import { system } from './theme/theme';

const App = () => {
  useEffect(() => {
    if (!isDesktop()) return;
    void (async () => {
      const { currentMonitor, getCurrentWindow, LogicalSize } = await import(
        '@tauri-apps/api/window'
      );
      const monitor = await currentMonitor();
      const scale = monitor?.scaleFactor ?? window.devicePixelRatio ?? 1;
      const availableWidth = monitor?.workArea.size.width ?? window.screen.availWidth;
      const availableHeight = monitor?.workArea.size.height ?? window.screen.availHeight;
      const width = Math.min(
        1000,
        Math.max(320, Math.floor(availableWidth / scale) - 24),
      );
      const height = Math.min(
        650,
        Math.max(320, Math.floor(availableHeight / scale) - 24),
      );
      await getCurrentWindow().setSize(new LogicalSize(width, height));
    })().catch(() => undefined);
  }, []);
  return (
    <ChakraProvider value={system}>
      <AppProvider>
        <Flex direction="column" height="100vh" bg="ink" overflow="hidden">
          <TopBar />
          <Box
            flex="1"
            minH="0"
            overflowY="auto"
            px={{ base: '16px', md: '22px' }}
            py={{ base: '14px', md: '18px' }}
          >
            <Box minH="full">
              <KeygenRouter />
            </Box>
          </Box>
        </Flex>
        <ToastStack />
        <AppDialogs />
      </AppProvider>
    </ChakraProvider>
  );
};

export default App;
