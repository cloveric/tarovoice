import { Pearl, PEARLS, voiceAt } from './pearl.js'

const root = document.documentElement
const all = (what, where = document) => [...where.querySelectorAll(what)]
const calm = matchMedia('(prefers-reduced-motion: reduce)'), dark = matchMedia('(prefers-color-scheme: dark)')

// --- The pearls ---
const pearls = all('canvas.pearl').map(canvas => {
    const seat = canvas.parentElement.querySelector('.seat')
    const pearl = Pearl.on(canvas, () => {
        const a = canvas.getBoundingClientRect(), b = seat.getBoundingClientRect()
        return { x: b.left - a.left + b.width / 2, y: b.top - a.top + b.height / 2, r: b.width / 2 }
    })
    return pearl
}).filter(Boolean)
if (!pearls.length) root.classList.add('plain')

function restless() { for (const pearl of pearls) { pearl.still = calm.matches; pearl.wake() } }
calm.addEventListener('change', restless)
restless()

const buttons = all('.choice button')
function show(name) {
    if (!PEARLS.includes(name)) name = 'dawn'
    root.dataset.pearl = name
    for (const pearl of pearls) pearl.look(PEARLS.indexOf(name), dark.matches)
    for (const button of buttons) button.setAttribute('aria-pressed', button.value === name)
}
show(root.dataset.pearl)
dark.addEventListener('change', () => show(root.dataset.pearl))

// The window on the page changes with the pearl.
const frame = document.querySelector('.window')
const address = (text, name) => text.replace(/window\/[a-z]+/, 'window/' + name)
async function dress(name) {
    const first = frame.querySelector('picture'), next = first.cloneNode(true), image = next.querySelector('img')
    const there = new Promise(done => { image.onload = done })
    next.querySelector('source').srcset = address(next.querySelector('source').getAttribute('srcset'), name)
    image.loading = 'eager'
    image.src = address(image.getAttribute('src'), name)
    await there
    if (root.dataset.pearl !== name) return
    frame.append(next)
    next.offsetWidth
    next.classList.add('on')
    setTimeout(() => { while (frame.firstElementChild !== next && frame.contains(next)) frame.firstElementChild.remove() }, 700)
}
if (root.dataset.pearl !== 'dawn') dress(root.dataset.pearl)
for (const button of buttons) button.addEventListener('click', () => {
    show(button.value)
    dress(button.value)
    try { localStorage.setItem('pearl', button.value) } catch {}
})

// --- One dictation after another, until somebody holds the key ---
const [stage] = pearls, key = document.querySelector('.try .key'), takes = all('.takes li')
const words = new Intl.Segmenter(root.lang, { granularity: 'word' })
let speaking = false, clock = 0
if (stage) {
    stage.onStep = dt => { clock = speaking ? clock + dt : 0 }
    stage.loudness = () => speaking ? voiceAt(clock) * .5 : 0   // this one is large, so it need not shout
}
const voice = to => stage?.motion.set(to)

function split(p, pieces) {
    for (const node of [...p.childNodes]) {
        if (node.nodeType !== Node.TEXT_NODE) continue
        node.replaceWith(...pieces(node.data).map(text => Object.assign(document.createElement('i'), { textContent: text })))
    }
    return all('i', p)
}
for (const take of takes) {
    const [said, wrote] = take.children
    take.said = split(said, text => [...words.segment(text)].map(part => part.segment))
    take.wrote = split(wrote, text => [...text])
}

class Stopped extends Error {}
let turn = 0, now = 0, release = null, seen = true
function rest(ms, mine) {
    return new Promise((done, stop) => setTimeout(() => mine === turn ? done() : stop(new Stopped()), ms))
}

/** `held` is there while somebody holds the key: it says when they let go. */
async function play(mine, held) {
    const take = takes[now], quick = () => held?.over && held.long ? .25 : 1
    now = (now + 1) % takes.length
    for (const other of takes) other.hidden = other !== take
    for (const piece of [...take.said, ...take.wrote]) piece.classList.remove('on')
    key.classList.add('down')
    voice('listening')
    await rest(350, mine)
    speaking = true
    for (const piece of take.said) {
        piece.classList.add('on')
        const wide = /[\u3040-\u30ff\u4e00-\u9fff]/.test(piece.textContent)
        const pause = /[，。、,.]/.test(piece.textContent)
        await rest((pause ? 260 : piece.textContent.length * (wide ? 135 : 62)) * quick(), mine)
    }
    speaking = false
    if (held && !held.over) await Promise.race([held.end, rest(6000, mine)])
    await rest(200, mine)
    key.classList.remove('down', 'held-now')
    voice('working')
    await rest(750, mine)
    voice('quiet')
    for (const piece of take.wrote) { piece.classList.add('on'); await rest(16, mine) }
}

async function show_on(first) {
    const mine = ++turn
    try {
        await rest(first, mine)
        for (;;) {
            while (!seen || document.hidden) await rest(400, mine)
            await play(mine)
            await rest(4200, mine)
        }
    } catch (error) { if (!(error instanceof Stopped)) throw error }
}

async function press() {
    if (release) return
    const mine = ++turn, since = performance.now(), held = { over: false, long: false }
    held.end = new Promise(done => { release = () => { held.long = performance.now() - since > 300; held.over = true; release = null; done() } })
    speaking = false
    if (stage?.still) { stage.still = false; stage.wake() }
    key.classList.add('held-now')
    try {
        await play(mine, held)
        await rest(7000, mine)
        calm.matches ? restless() : show_on(0)
    } catch (error) { if (!(error instanceof Stopped)) throw error }
}
key.addEventListener('pointerdown', event => { if (event.button) return; key.setPointerCapture(event.pointerId); press() })
for (const end of ['pointerup', 'pointercancel', 'blur']) key.addEventListener(end, () => release?.())
key.addEventListener('contextmenu', event => event.preventDefault())
key.addEventListener('keydown', event => { if (event.key === ' ' || event.key === 'Enter') { event.preventDefault(); if (!event.repeat) press() } })
key.addEventListener('keyup', event => { if (event.key === ' ' || event.key === 'Enter') release?.() })

new IntersectionObserver(([entry]) => { seen = entry.isIntersecting }).observe(document.querySelector('.stage'))
if (calm.matches) for (const piece of [...takes[0].said, ...takes[0].wrote]) piece.classList.add('on')
else show_on(900)

// --- The correction is made when it comes into view ---
new IntersectionObserver((entries, watch) => {
    for (const { isIntersecting, target } of entries) if (isIntersecting) { target.classList.add('play'); watch.unobserve(target) }
}, { threshold: .6 }).observe(document.querySelector('.proof'))
