import {defineConfig} from 'vite'
import tailwindcss from '@tailwindcss/vite'
import {fileURLToPath} from 'node:url'
export default defineConfig({base:'./',plugins:[tailwindcss()],esbuild:{jsx:'automatic'},resolve:{alias:{'@':fileURLToPath(new URL('./src',import.meta.url))}}})
