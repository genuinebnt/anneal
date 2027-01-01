// SPOILER: source of C14, Ferris wheel.
use std::cell::RefCell;
use std::env;
use std::num::NonZeroU16;

#[derive(Debug)]
enum Refusal {
    Torn,
    TooYoung,
}

struct Ticket<'a> {
    name: &'a str,
    age: u8,
    cabin: &'a str,
    turns: u32,
}

const fn limit(kilos: u16) -> Option<NonZeroU16> {
    NonZeroU16::new(kilos)
}

/// How much each cabin carries. There is no cabin 13.
static CABINS: [Option<NonZeroU16>; 16] = [
    limit(300), limit(280), limit(300), limit(95), limit(300), limit(280), limit(300), limit(260),
    limit(300), limit(280), limit(300), limit(260), limit(300), limit(0), limit(300), limit(280),
];

#[inline(never)]
fn read_ticket(line: &str) -> Result<Ticket<'_>, Refusal> {
    let mut parts = line.split(':');
    let name = parts.next().ok_or(Refusal::Torn)?;
    let age = parts.next().ok_or(Refusal::Torn)?;
    let cabin = parts.next().ok_or(Refusal::Torn)?;
    let turns = parts.next().ok_or(Refusal::Torn)?;
    let age = age.parse().unwrap_or(0);
    if age < 12 {
        return Err(Refusal::TooYoung);
    }
    Ok(Ticket { name, age, cabin, turns: turns.parse::<u8>().unwrap_or(1).into() })
}

#[inline(never)]
fn badge(name: &str) -> (char, &str) {
    let first = name.chars().next().expect("a rider has a name");
    (first, &name[..name.len().min(3)])
}

#[inline(never)]
fn room_left(cabin: usize, age: u8) -> u16 {
    let limit = CABINS[cabin].unwrap().get();
    limit - (u16::from(age) + 40)
}

#[inline(never)]
fn speed(room: u16, turns: u32, cabin: usize) -> u32 {
    u32::from(room) / ((turns * 5 + cabin as u32) % 32)
}

#[inline(never)]
fn echo(bell: &RefCell<u32>) {
    *bell.borrow_mut() += 1;
}

#[inline(never)]
fn ring(bell: &RefCell<u32>, name: &str, first: char) {
    let mut rings = bell.borrow_mut();
    *rings += 1;
    if name.chars().next_back() == Some(first) {
        echo(bell);
    }
}

fn main() -> Result<(), Refusal> {
    let Some(line) = env::args().nth(1) else {
        println!("usage: ferris NAME:AGE:CABIN:TURNS");
        return Ok(());
    };
    let ticket = read_ticket(&line)?;
    let (first, label) = badge(ticket.name);
    let cabin: usize = ticket.cabin.parse::<u8>().unwrap().into();
    let room = room_left(cabin, ticket.age);
    let speed = speed(room, ticket.turns, cabin);
    let bell = RefCell::new(0);
    ring(&bell, ticket.name, first);
    println!("[{label}] goes round {} times at speed {speed}. Bell: {}.", ticket.turns, bell.borrow());
    Ok(())
}
