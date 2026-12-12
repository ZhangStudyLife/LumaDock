import { installBridge } from './bridge.mjs'
import { getGlassEngine } from './src/components/liquid-glass/engine'

installBridge(window, getGlassEngine)
