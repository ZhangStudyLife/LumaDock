import { installBridge } from './bridge.mjs'
import { getGlassEngine } from './src/components/liquid-glass/engine'

installBridge(window, getGlassEngine)

// Tailwind previously discovered !visible in the legacy host. Retain the original stylesheet.
