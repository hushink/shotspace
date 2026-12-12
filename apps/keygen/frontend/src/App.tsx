import { Box, ChakraProvider, Flex } from '@chakra-ui/react';
import { AppProvider } from './app/AppContext';
import { KeygenRouter } from './app/KeygenRouter';
import { TopBar } from './components/layout/TopBar';
import { ToastStack } from './components/ui/Primitives';
import { AppDialogs } from './features/dialogs/DeleteDialogs';
import { system } from './theme/theme';

const App = () => {
  return (
    <ChakraProvider value={system}>
      <AppProvider>
        <Flex direction="column" height="100vh" bg="ink" overflow="hidden">
          <TopBar />
          <Box
            flex="1"
            minH="0"
            overflowY="auto"
            px={{ base: '20px', xl: '40px' }}
            py={{ base: '20px', xl: '30px' }}
          >
            <Box height="full" minH="680px">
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
