import { createSignal } from 'solid-js'
import { Navbar, HeroSection } from './sections/HeroSection'
import { Footer } from './sections/Footer'
import { Reading } from './sections/Reading'

export function App() {
  const [selection, select] = createSignal<string>()
  return <>
    <Navbar />
    <main>
      <HeroSection select={select} />
      <Reading selected={selection()} select={select} />
    </main>
    <Footer />
  </>
}
