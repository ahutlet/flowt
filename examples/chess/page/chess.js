"use strict";

// Draws the board and sends moves. It knows no chess: which moves are allowed,
// how they are written, who has won and who stands better all come from the
// program in Flowt, which gets every move of the game with each question.

const names = { k: "king", q: "queen", r: "rook", b: "bishop", n: "knight", p: "pawn" };
const find = (id) => document.getElementById(id);
const board = find("board");

// What has to survive a reload. Each tab has its own game, and a new tab starts
// with the last one.
const kept = {
  moves: [],
  you: "white",
  level: 3,
  isTurned: false,
  isStarted: false,
  hasResigned: false,
};

let game = null; // the last answer of the server about the game
let shown = 0; // which position is on the board, 0 for the start
let round = 0; // goes up when an answer that is still on its way isn't wanted any more
let isSending = false; // your move is on its way
let isThinking = false; // the engine is at work
let lastThought = null;
let levels = [];
let tryAgain = null;

function keep() {
  const text = JSON.stringify(kept);
  try {
    sessionStorage.setItem("chess", text);
    localStorage.setItem("chess", text);
  } catch {
    // Without storage the game only lasts until the page is closed.
  }
}

function remember() {
  try {
    const old = JSON.parse(sessionStorage.getItem("chess") ?? localStorage.getItem("chess") ?? "null");
    if (old && Array.isArray(old.moves)) Object.assign(kept, old);
  } catch {
    // Then it starts with a new game.
  }
}

// Asking the server

async function ask(path, fields, signal) {
  let answer;
  try {
    const body = fields && new URLSearchParams(fields);
    answer = await fetch(path, { method: body ? "POST" : "GET", body, signal });
  } catch (error) {
    if (error.name === "AbortError") throw error;
    throw new Error("The engine doesn't answer. Is the program still running?");
  }
  const type = answer.headers.get("Content-Type") ?? "";
  if (!type.includes("json")) throw new Error("The engine had a problem with this position.");
  const data = await answer.json();
  if (!answer.ok) throw new Error(data.problem);
  return data;
}

function showProblem(error, again) {
  find("problem").hidden = false;
  find("problem-text").textContent = error.message;
  find("retry").hidden = !again;
  tryAgain = again;
}

find("retry").onclick = () => {
  find("problem").hidden = true;
  tryAgain?.();
};

// Playing

const isOver = () => kept.hasResigned || Boolean(game?.ending);
const isNow = () => game && shown === game.positions.length - 1;
const canMove = () =>
  kept.isStarted && !isSending && !isThinking && !isOver() && isNow() && game.turn === kept.you && !isSettingUp();

// Asks what the game looks like after these moves, and shows it.
async function load(moves) {
  const mine = ++round;
  const next = await ask("/game", { moves: moves.join(" ") });
  if (mine !== round) return false;
  kept.moves = moves;
  game = next;
  shown = game.positions.length - 1;
  keep();
  return true;
}

async function playMove(move) {
  isSending = true;
  choose(null);
  try {
    if (!(await load([...kept.moves, move]))) return;
  } catch (error) {
    draw();
    showProblem(error, null);
    return;
  } finally {
    isSending = false;
  }
  find("problem").hidden = true;
  draw();
  speak();
  letEngineMove();
}

async function letEngineMove() {
  if (!kept.isStarted || isOver() || game.turn === kept.you) return;
  let mine = round;
  isThinking = true;
  draw();
  try {
    // A move that comes at once is hard to follow.
    const pause = new Promise((done) => setTimeout(done, 450));
    const reply = await ask("/move", { moves: kept.moves.join(" "), level: kept.level });
    await pause;
    if (mine !== round) return;
    mine++; // loading is a new round
    if (!(await load([...kept.moves, reply.move]))) return;
    isThinking = false;
    lastThought = reply.found ?? { depth: 0 }; // it knows some moves without thinking
    find("problem").hidden = true;
    draw();
    speak();
  } catch (error) {
    if (mine !== round) return;
    isThinking = false;
    draw();
    showProblem(error, letEngineMove);
  }
}

async function startGame(you, level) {
  Object.assign(kept, {
    you: you === "random" ? (Math.random() < 0.5 ? "white" : "black") : you,
    level,
    isStarted: true,
    hasResigned: false,
  });
  kept.isTurned = kept.you === "black";
  isThinking = false;
  lastThought = null;
  try {
    if (!(await load([]))) return;
  } catch (error) {
    showProblem(error, () => startGame(you, level));
    return;
  }
  find("problem").hidden = true;
  showSetup(false);
  draw();
  // On a phone the button is below the board.
  window.scrollTo({ top: 0, behavior: "smooth" });
  letEngineMove();
}

// Goes back to the last position in which you had a choice.
async function takeBack() {
  const you = kept.you === "white" ? 0 : 1;
  let count = kept.moves.length - 1;
  while (count > you && count % 2 !== you) count--;
  if (count < you) return;
  isThinking = false;
  lastThought = null;
  kept.hasResigned = false;
  choose(null);
  try {
    if (!(await load(kept.moves.slice(0, count)))) return;
  } catch (error) {
    showProblem(error, takeBack);
    return;
  }
  draw();
  letEngineMove();
}

const canTakeBack = () => kept.isStarted && !isSending && kept.moves.length > (kept.you === "white" ? 0 : 1);

function resign() {
  round++;
  isThinking = false;
  kept.hasResigned = true;
  keep();
  draw();
}

// The board. The server names its squares in one text of 64 letters, from a8 to
// h1, with a dot for an empty square.

const squares = [];
const pieces = [];
let chosen = null; // the square of the piece that was picked up
let held = null; // the piece under the finger or the mouse
let cursor = null; // the square chosen with the arrow keys

const nameOf = (at) => "abcdefgh"[at % 8] + (8 - Math.floor(at / 8));
const squareOf = (name) => "abcdefgh".indexOf(name[0]) + (8 - Number(name[1])) * 8;
const picture = (letter) =>
  `url(pieces/${letter === letter.toUpperCase() ? "white" : "black"}_${names[letter.toLowerCase()]}.svg)`;

// Where a square is on the screen, counted from the top left. Turning the board
// around and finding a square on the screen are the same calculation.
const turned = (at) => (kept.isTurned ? 63 - at : at);

function makeBoard() {
  for (let at = 0; at < 64; at++) {
    const square = document.createElement("div");
    square.className = (at + Math.floor(at / 8)) % 2 ? "square dark" : "square";
    board.append(square);
    squares.push(square);
  }
}

function drawSquares() {
  const position = game?.positions[shown];
  const last = position?.move ? [squareOf(position.move), squareOf(position.move.slice(2))] : [];
  const check = position?.check ? squareOf(position.check) : null;
  const open = chosen === null ? [] : targetsOf(chosen);
  squares.forEach((square, place) => {
    const at = turned(place);
    square.classList.toggle("last", last.includes(at));
    square.classList.toggle("check", at === check);
    square.classList.toggle("chosen", at === chosen);
    square.classList.toggle("open", open.includes(at));
    square.classList.toggle("capture", open.includes(at) && position.board[at] !== ".");
    square.classList.toggle("cursor", at === cursor);
    const file = place >= 56 ? `<span class="note file">${nameOf(at)[0]}</span>` : "";
    const rank = place % 8 === 0 ? `<span class="note rank">${nameOf(at)[1]}</span>` : "";
    if (square.dataset.notes !== file + rank) {
      square.dataset.notes = file + rank;
      square.innerHTML = file + rank;
    }
  });
  board.classList.toggle("yours", canMove());
}

function put(piece, isStill = false) {
  const place = turned(piece.at);
  piece.element.classList.toggle("still", isStill);
  piece.element.style.transform = `translate(${(place % 8) * 100}%, ${Math.floor(place / 8) * 100}%)`;
}

function makePiece(letter, at) {
  const element = document.createElement("div");
  element.className = "piece";
  element.style.backgroundImage = picture(letter);
  board.append(element);
  const piece = { letter, at, element };
  pieces.push(piece);
  put(piece, true);
  return piece;
}

const distance = (one, other) =>
  Math.hypot((one % 8) - (other % 8), Math.floor(one / 8) - Math.floor(other / 8));

// Moves the pieces to where they are now. Those that stay are left alone, the
// others go to the nearest place that is missing one like them.
function drawPieces() {
  const missing = new Map();
  [...(game?.positions[shown].board ?? "")].forEach((letter, at) => {
    if (letter !== ".") missing.set(at, letter);
  });
  let free = [];
  for (const piece of pieces) {
    if (missing.get(piece.at) === piece.letter) missing.delete(piece.at);
    else free.push(piece);
  }
  const isWhite = (letter) => letter === letter.toUpperCase();
  const send = (fits, most) => {
    for (const [at, letter] of [...missing]) {
      const near = free
        .filter((piece) => fits(piece.letter, letter) && distance(piece.at, at) <= most)
        .sort((a, b) => distance(a.at, at) - distance(b.at, at))[0];
      if (!near) continue;
      free = free.filter((piece) => piece !== near);
      missing.delete(at);
      near.at = at;
      if (near.letter !== letter) {
        near.letter = letter;
        near.element.style.backgroundImage = picture(letter);
      }
      near.element.classList.add("moving");
      setTimeout(() => near.element.classList.remove("moving"), 260);
    }
  };
  send((mine, wanted) => mine === wanted, 12);
  // A pawn that became another piece, or the other way around when looking back.
  send((mine, wanted) => isWhite(mine) === isWhite(wanted), 1.5);
  for (const piece of free) {
    pieces.splice(pieces.indexOf(piece), 1);
    piece.element.classList.add("gone");
    setTimeout(() => piece.element.remove(), 200);
  }
  for (const [at, letter] of missing) makePiece(letter, at);
  for (const piece of pieces) if (piece !== held?.piece) put(piece);
}

const movesFrom = (at) => (canMove() ? game.moves.filter((move) => squareOf(move) === at) : []);
const targetsOf = (at) => [...new Set(movesFrom(at).map((move) => squareOf(move.slice(2))))];

function choose(at) {
  chosen = at;
  drawSquares();
}

// Plays the move between these squares, if there is one. Returns whether there is.
function go(from, to) {
  const moves = movesFrom(from).filter((move) => squareOf(move.slice(2)) === to);
  if (moves.length === 0) return false;
  if (moves.length === 1) playMove(moves[0]);
  else askPromotion(moves, to);
  return true;
}

// Several moves between the same squares differ in what the pawn becomes.
function askPromotion(moves, to) {
  const place = turned(to);
  const isTop = place < 8;
  const shade = document.createElement("div");
  shade.className = "shade";
  const list = document.createElement("div");
  list.className = "promotion";
  list.style.left = `${(place % 8) * 12.5}%`;
  list.style[isTop ? "top" : "bottom"] = "0";
  const close = () => {
    shade.remove();
    list.remove();
    choose(null);
    drawPieces();
  };
  const order = [..."qnrb"].map((letter) => moves.find((move) => move.endsWith(letter)));
  for (const move of isTop ? order : order.reverse()) {
    const button = document.createElement("button");
    const letter = move.at(-1);
    button.style.backgroundImage = picture(kept.you === "white" ? letter.toUpperCase() : letter);
    button.setAttribute("aria-label", names[letter]);
    button.onclick = () => {
      shade.remove();
      list.remove();
      playMove(move);
    };
    list.append(button);
  }
  const stop = (event) => event.stopPropagation();
  list.onpointerdown = stop;
  shade.onpointerdown = (event) => {
    stop(event);
    close();
  };
  list.onkeydown = (event) => {
    event.stopPropagation();
    if (event.key === "Escape") close();
  };
  board.append(shade, list);
  list.querySelector("button").focus({ preventScroll: true });
}

function squareUnder(event) {
  const box = board.getBoundingClientRect();
  const x = Math.floor(((event.clientX - box.left) / box.width) * 8);
  const y = Math.floor(((event.clientY - box.top) / box.height) * 8);
  return x >= 0 && x < 8 && y >= 0 && y < 8 ? turned(y * 8 + x) : null;
}

board.onpointerdown = (event) => {
  if (event.button !== 0 || held) return;
  const at = squareUnder(event);
  cursor = null;
  if (at === null || !canMove()) return;
  event.preventDefault();
  board.focus({ preventScroll: true });
  if (chosen !== null && at !== chosen && go(chosen, at)) return;
  const piece = pieces.find((other) => other.at === at);
  if (!piece || movesFrom(at).length === 0) return choose(null);
  held = { piece, from: at, x: event.clientX, y: event.clientY, wasChosen: chosen === at, isDragged: false };
  board.setPointerCapture(event.pointerId);
  choose(at);
};

board.onpointermove = (event) => {
  if (!held) return;
  const isFar = Math.hypot(event.clientX - held.x, event.clientY - held.y) > 4;
  if (!held.isDragged && !isFar) return;
  held.isDragged = true;
  const box = board.getBoundingClientRect();
  const size = box.width / 8;
  // A finger hides what is under it, so the piece is a little above and larger.
  const isTouch = event.pointerType === "touch";
  const x = event.clientX - box.left - size / 2;
  const y = event.clientY - box.top - size / 2 - (isTouch ? size * 0.7 : 0);
  held.piece.element.classList.add("held");
  board.classList.add("holding");
  held.piece.element.style.transform = `translate(${x}px, ${y}px) scale(${isTouch ? 1.6 : 1})`;
  const under = squareUnder(event);
  const isOpen = targetsOf(held.from).includes(under);
  squares.forEach((square, place) => square.classList.toggle("under", isOpen && turned(place) === under));
};

function drop(event) {
  if (!held) return;
  const { piece, from, wasChosen, isDragged } = held;
  held = null;
  piece.element.classList.remove("held");
  board.classList.remove("holding");
  squares.forEach((square) => square.classList.remove("under"));
  const to = event.type === "pointerup" ? squareUnder(event) : null;
  if (isDragged && to !== null && targetsOf(from).includes(to)) {
    // It is there already, so it doesn't have to slide.
    const taken = pieces.find((other) => other.at === to);
    if (taken) taken.element.classList.add("gone");
    piece.at = to;
    put(piece, true);
    go(from, to);
    return;
  }
  put(piece);
  if (!isDragged && wasChosen) choose(null);
}
board.onpointerup = drop;
board.onpointercancel = drop;
board.oncontextmenu = (event) => held && event.preventDefault();

// Without a mouse

const steps = { ArrowUp: -8, ArrowDown: 8, ArrowLeft: -1, ArrowRight: 1 };

board.onkeydown = (event) => {
  if (event.key in steps) {
    event.preventDefault();
    event.stopPropagation();
    const place = turned(cursor ?? turned(60));
    const next = place + steps[event.key];
    const isSide = event.key === "ArrowLeft" || event.key === "ArrowRight";
    const isInside = next >= 0 && next < 64 && !(isSide && Math.floor(next / 8) !== Math.floor(place / 8));
    cursor = turned(isInside ? next : place);
    const letter = game?.positions[shown].board[cursor] ?? ".";
    const colour = letter === letter.toUpperCase() ? "white" : "black";
    say(letter === "." ? nameOf(cursor) : `${nameOf(cursor)}, ${colour} ${names[letter.toLowerCase()]}`);
    drawSquares();
  } else if ((event.key === "Enter" || event.key === " ") && cursor !== null) {
    event.preventDefault();
    if (chosen !== null && chosen !== cursor && go(chosen, cursor)) return;
    choose(movesFrom(cursor).length > 0 && chosen !== cursor ? cursor : null);
  } else if (event.key === "Escape") {
    cursor = null;
    choose(null);
  }
};

document.onkeydown = (event) => {
  if (!game || !kept.isStarted || event.target.matches("input") || event.ctrlKey || event.metaKey || event.altKey) return;
  if (event.key === "ArrowLeft") show(shown - 1);
  else if (event.key === "ArrowRight") show(shown + 1);
  else if (event.key === "Home") show(0);
  else if (event.key === "End") show(game.positions.length - 1);
  else if (event.key === "f") flip();
  else return;
  event.preventDefault();
};

function say(words) {
  find("spoken").textContent = words;
}

function speak() {
  const last = game.positions.at(-1).written;
  if (last) say(`${game.turn === "white" ? "Black" : "White"} played ${last}. ${isOver() ? resultText() : ""}`);
}

// Looking back

function show(place) {
  if (!game) return;
  shown = Math.max(0, Math.min(place, game.positions.length - 1));
  chosen = null;
  draw();
}

function flip() {
  kept.isTurned = !kept.isTurned;
  keep();
  draw();
}

// Around the board

const levelName = () => levels[kept.level - 1]?.name ?? "";
const otherSide = (side) => (side === "white" ? "black" : "white");

function winner() {
  if (kept.hasResigned) return otherSide(kept.you);
  return game?.ending?.winner ?? "";
}

function resultText() {
  if (kept.hasResigned) return "You resigned.";
  const reason = game.ending.reason;
  if (!game.ending.winner) return `${reason}. The game is a draw.`;
  return `${reason}. ${game.ending.winner === kept.you ? "You won." : "The engine won."}`;
}

function drawPlayer(strip, side) {
  const position = game?.positions[shown];
  const isEngine = kept.isStarted && side !== kept.you;
  const name = document.createElement("div");
  name.className = "player-name";
  name.textContent = !kept.isStarted ? (side === "white" ? "White" : "Black") : isEngine ? "Engine" : "You";
  if (isEngine) {
    const level = document.createElement("small");
    level.textContent = levelName();
    name.append(level);
  }

  const taken = document.createElement("div");
  taken.className = "taken";
  const letters = [...((side === "white" ? position?.white_took : position?.black_took) ?? "")];
  letters.sort((a, b) => "QRBNP".indexOf(a) - "QRBNP".indexOf(b));
  letters.forEach((letter, place) => {
    const small = document.createElement("i");
    if (place > 0 && letters[place - 1] !== letter) small.className = "new-kind";
    small.style.backgroundImage = picture(side === "white" ? letter.toLowerCase() : letter);
    taken.append(small);
  });
  const lead = (position?.lead ?? 0) * (side === "white" ? 1 : -1);
  if (lead > 0) {
    const points = document.createElement("span");
    points.textContent = `+${lead}`;
    taken.append(points);
  }

  const says = document.createElement("div");
  says.className = "player-says";
  if (isEngine && isThinking) {
    says.innerHTML = "Thinking<span class='dots'><b></b><b></b><b></b></span>";
  } else if (isEngine && lastThought && !isOver()) {
    says.textContent = lastThought.depth
      ? `${lastThought.depth} ${lastThought.depth === 1 ? "half-move" : "half-moves"} ahead`
      : "Knows this opening";
  } else if (kept.isStarted && side === kept.you && canMove()) {
    says.textContent = "Your move";
  } else if (kept.isStarted && side === kept.you && !isNow() && !isOver()) {
    const back = document.createElement("button");
    back.className = "to-now";
    back.textContent = "Back to the game";
    back.onclick = () => show(game.positions.length - 1);
    says.append(back);
  }
  strip.replaceChildren(name, taken, says);
}

function drawMoves() {
  const list = find("moves");
  const row = (number) => {
    const line = document.createElement("li");
    const label = document.createElement("span");
    label.textContent = `${number}.`;
    line.append(label);
    return line;
  };
  const lines = [];
  game.positions.slice(1).forEach((position, place) => {
    if (place % 2 === 0) lines.push(row(place / 2 + 1));
    const button = document.createElement("button");
    button.type = "button";
    button.textContent = position.written;
    if (place + 1 === shown) {
      button.className = "shown";
      button.setAttribute("aria-current", "true");
    }
    button.onclick = () => show(place + 1);
    lines.at(-1).append(button);
  });
  if (lines.length === 0) {
    const empty = document.createElement("li");
    empty.className = "empty";
    empty.textContent = "No moves yet.";
    lines.push(empty);
  }
  list.replaceChildren(...lines);
  const now = list.querySelector(".shown");
  if (now) {
    const row = now.parentElement;
    const isAbove = row.offsetTop < list.scrollTop + list.offsetTop;
    const isBelow = row.offsetTop + row.offsetHeight > list.scrollTop + list.offsetTop + list.clientHeight;
    if (isAbove || isBelow) list.scrollTop = row.offsetTop - list.offsetTop - list.clientHeight / 2;
    if (list.scrollWidth > list.clientWidth) now.scrollIntoView({ block: "nearest", inline: "center" });
  }
}

const isSettingUp = () => !find("setup").hidden;

function showSetup(isOpen) {
  find("setup").hidden = !isOpen;
  find("game").hidden = isOpen;
  find("keep-playing").hidden = !kept.isStarted;
}

let isSure = false; // resigning takes two clicks

function askResign(isAsking) {
  isSure = isAsking;
  find("resign").classList.toggle("sure", isAsking);
  find("resign-text").textContent = isAsking ? "Really?" : "Resign";
}

function draw() {
  if (!canMove()) chosen = null;
  drawSquares();
  drawPieces();
  const bottom = kept.isTurned ? "black" : "white";
  drawPlayer(find("player-bottom"), bottom);
  drawPlayer(find("player-top"), otherSide(bottom));
  find("scale").classList.toggle("turned", kept.isTurned);
  if (!game) return;

  drawMoves();
  find("opening").textContent = game.opening;
  const end = game.positions.length - 1;
  find("go-first").disabled = find("go-back").disabled = shown === 0;
  find("go-next").disabled = find("go-last").disabled = shown === end;
  find("take-back").disabled = !canTakeBack();
  find("resign").disabled = isOver();
  askResign(false);
  find("result").hidden = !isOver();
  find("new-game").hidden = isOver();
  if (isOver()) {
    const won = winner();
    find("result-score").textContent = won === "white" ? "1\u20130" : won === "black" ? "0\u20131" : "\u00bd\u2013\u00bd";
    find("result-text").textContent = resultText();
  }
  document.title = isOver() ? resultText() : canMove() ? "Your move" : "Chess";
  look();
}

// What the engine sees

const looks = new Map(); // answers about positions that were shown before
let looking = null;

const inPawns = (points) => (Math.abs(points) / 100).toFixed(2);
const signed = (points) => (points > 0 ? "+" : points < 0 ? "\u2212" : "") + inPawns(points);

async function look() {
  const moves = kept.moves.slice(0, shown).join(" ");
  looking?.abort();
  if (looks.has(moves)) return drawLook(looks.get(moves));
  looking = new AbortController();
  const { signal } = looking;
  try {
    const answer = await ask("/look", { moves }, signal);
    const seen = { ...answer, ...answer.found };
    looks.set(moves, seen);
    if (!signal.aborted) drawLook(seen);
  } catch (error) {
    if (error.name !== "AbortError" && find("problem").hidden) showProblem(error, look);
  }
}

function describe(points) {
  const better = points > 0 ? "White" : "Black";
  const much = Math.abs(points);
  if (much < 15) return "About even";
  if (much < 60) return `${better} is slightly better`;
  if (much < 150) return `${better} is better`;
  if (much < 400) return `${better} is much better`;
  return `${better} is winning`;
}

let openTopic = null;

function drawLook(seen) {
  drawScale(seen);
  const total = signed(seen.total);
  find("total").textContent = total;
  find("total").classList.toggle("long", total.length > 6);
  find("verdict").textContent = describe(seen.total);
  // These have to fit on one line, so that nothing moves.
  let phase = `${seen.middlegame}% of pieces left`;
  if (seen.middlegame === 100) phase = "All pieces still there";
  if (seen.middlegame < 25) phase = "Endgame";
  if (seen.percent < 100) phase = `Only ${seen.percent}% of it counts`;
  find("phase").textContent = phase;
  find("phase").title = seen.percent < 100 ? `This is hard to win, so only ${seen.percent}% of the lead counts.` : "";

  const list = find("topics");
  if (list.children.length !== seen.topics.length) list.replaceChildren(...seen.topics.map(makeTopic));
  seen.topics.forEach((topic, place) => drawTopic(list.children[place], topic));

  const isEnd = shown === game.positions.length - 1 && game.ending;
  if (isEnd) {
    find("ahead").textContent = `${game.ending.reason}.`;
  } else if (seen.depth) {
    const words = [`A quick look ${seen.depth} ${seen.depth === 1 ? "half-move" : "half-moves"} ahead says `];
    if (seen.mate) words.push(tag("b", `${seen.mate > 0 ? "White" : "Black"} gives checkmate in ${Math.abs(seen.mate)}`));
    else words.push(tag("b", signed(seen.score)));
    seen.line.slice(0, 5).forEach((move, place) => {
      const half = shown + place;
      const number = `${Math.floor(half / 2) + 1}${half % 2 ? "\u2026" : "."} `;
      words.push(place === 0 ? ", with " : " ", tag("span", half % 2 === 0 || place === 0 ? number + move : move));
    });
    find("ahead").replaceChildren(...words, ".");
  }
}

function tag(name, words) {
  const element = document.createElement(name);
  element.textContent = words;
  return element;
}

function makeTopic(topic, place) {
  const line = document.createElement("li");
  line.innerHTML =
    '<button type="button" aria-expanded="false"><span class="worth"></span><b></b><span class="worth"></span><span class="beam"><i></i></span></button><p class="meaning" hidden></p>';
  line.querySelector("b").textContent = topic.name;
  line.querySelector(".meaning").textContent = topic.meaning;
  const button = line.querySelector("button");
  button.title = topic.meaning;
  button.onclick = () => {
    openTopic = openTopic === place ? null : place;
    [...find("topics").children].forEach((other, at) => {
      other.querySelector(".meaning").hidden = at !== openTopic;
      other.querySelector("button").setAttribute("aria-expanded", at === openTopic);
    });
  };
  return line;
}

// The bar goes to the side that is ahead. A pawn or more fills it.
function drawTopic(line, topic) {
  const ahead = topic.white - topic.black;
  const [white, black] = line.querySelectorAll(".worth");
  white.textContent = signed(topic.white) || "0.00";
  black.textContent = signed(topic.black) || "0.00";
  white.classList.toggle("better", ahead > 0);
  black.classList.toggle("better", ahead < 0);
  line.classList.toggle("nothing", topic.white === 0 && topic.black === 0);
  const beam = line.querySelector("i");
  beam.className = ahead >= 0 ? "white" : "black";
  const width = Math.min(1, Math.abs(ahead) / 100) * 50;
  beam.style.width = ahead === 0 ? "0" : `max(3px, ${width}%)`;
}

// The curve only decides how far the bar goes: a pawn matters much, and the
// tenth one hardly.
function drawScale(seen) {
  const isMate = Math.abs(seen.score) > 29000;
  const part = isMate ? (seen.score > 0 ? 1 : 0) : 1 / (1 + Math.exp(-seen.score / 260));
  find("scale").style.setProperty("--white", isMate ? part : Math.min(0.97, Math.max(0.03, part)));
  const words = seen.mate ? `Checkmate in ${Math.abs(seen.mate)}` : signed(seen.score);
  find("scale").setAttribute("aria-label", `Who stands better: ${words}`);
  find("scale").title = words;
}

// The start

function drawLevels() {
  const field = find("levels");
  levels.forEach((level, place) => {
    const label = document.createElement("label");
    label.innerHTML = '<input type="radio" name="level"><span><b></b><span class="strength" aria-hidden="true"></span><small></small></span>';
    const input = label.querySelector("input");
    input.value = place + 1;
    input.checked = place + 1 === kept.level;
    label.querySelector("b").textContent = level.name;
    label.querySelector("small").textContent = level.meaning;
    label.querySelector(".strength").innerHTML = levels.map((_, at) => `<i class="${at <= place ? "on" : ""}"></i>`).join("");
    field.append(label);
  });
}

find("setup-form").onsubmit = (event) => {
  event.preventDefault();
  const form = new FormData(event.target);
  startGame(form.get("colour"), Number(form.get("level")));
};
find("keep-playing").onclick = () => {
  showSetup(false);
  draw();
};
find("new-game").onclick = find("again").onclick = () => {
  showSetup(true);
  draw();
};
find("take-back").onclick = takeBack;
find("flip").onclick = flip;
find("resign").onclick = () => (isSure ? resign() : askResign(true));
find("resign").onblur = () => askResign(false);
find("go-first").onclick = () => show(0);
find("go-back").onclick = () => show(shown - 1);
find("go-next").onclick = () => show(shown + 1);
find("go-last").onclick = () => show(game.positions.length - 1);

async function start() {
  find("problem").hidden = true;
  try {
    levels = levels.length ? levels : await ask("/levels");
    if (!find("levels").querySelector("label")) drawLevels();
    await load(kept.moves);
  } catch (error) {
    // A game that the server doesn't accept can't go on.
    if (levels.length && kept.moves.length && !error.message.startsWith("The engine")) {
      Object.assign(kept, { moves: [], isStarted: false, hasResigned: false });
      keep();
      return start();
    }
    return showProblem(error, start);
  }
  showSetup(!kept.isStarted);
  draw();
  letEngineMove();
}

remember();
makeBoard();
start();
