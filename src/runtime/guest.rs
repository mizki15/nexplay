use anyhow::{ensure, Context, Result};
use nexplay::protocol::{input, World, MAX_BYTES};
use wasmparser::{Parser, Payload};
use wasmtime::*;
const FUEL: u64 = 2_000_000;
type Host = Store<StoreLimits>;
type Getter = TypedFunc<(), u32>;

pub fn compile(bytes: &[u8]) -> Result<Module> {
    let mut memories = 0;
    for payload in Parser::new(0).parse_all(bytes) {
        match payload? {
            Payload::StartSection { .. } => anyhow::bail!("start section forbidden"),
            Payload::MemorySection(section) => {
                for item in section {
                    let m = item?;
                    memories += 1;
                    ensure!(
                        !m.shared
                            && !m.memory64
                            && m.maximum.is_some_and(|max| max <= 1024)
                            && m.page_size_log2.is_none(),
                        "require bounded wasm32 memory <=64 MiB"
                    );
                }
            }
            Payload::ImportSection(section) => ensure!(section.count() == 0, "imports forbidden"),
            _ => {}
        }
    }
    ensure!(memories == 1, "require one memory");
    let engine = Engine::new(Config::new().consume_fuel(true))?;
    let module = Module::new(&engine, bytes)?;
    ensure!(
        matches!(module.get_export("memory"), Some(ExternType::Memory(_))),
        "missing memory export"
    );
    for (name, n) in [
        ("abi_version", 0),
        ("init", 2),
        ("input_ptr", 0),
        ("output_ptr", 0),
        ("output_len", 0),
        ("tick", 1),
    ] {
        let Some(ExternType::Func(f)) = module.get_export(name) else {
            anyhow::bail!("missing {name}")
        };
        ensure!(
            f.params().len() == n
                && f.params().all(|t| t.is_i32())
                && f.results().len() == 1
                && f.results().all(|t| t.is_i32()),
            "invalid signature for {name}"
        );
    }
    Ok(module)
}

pub struct Guest {
    store: Host,
    memory: Memory,
    tick: TypedFunc<u32, u32>,
    input: Getter,
    output: Getter,
    len: Getter,
    pub world: World,
    buffer: Vec<u8>,
    materials: usize,
}
fn bounds(a: usize, b: usize, n: usize, size: usize) -> Result<()> {
    ensure!(
        a.is_multiple_of(4)
            && b.is_multiple_of(4)
            && (8..=MAX_BYTES).contains(&n)
            && a <= size.saturating_sub(32)
            && size >= 32
            && b <= size
            && n <= size - b
            && (a + 32 <= b || b + n <= a),
        "invalid or overlapping ABI buffers"
    );
    Ok(())
}
impl Guest {
    pub fn new(p: &super::package::Package) -> Result<Self> {
        let limits = StoreLimitsBuilder::new()
            .memory_size(64 << 20)
            .memories(1)
            .instances(1)
            .tables(1)
            .table_elements(65536)
            .build();
        let mut store = Store::new(p.module.engine(), limits);
        store.limiter(|s| s);
        store.set_fuel(FUEL)?;
        let i = Instance::new(&mut store, &p.module, &[])?;
        let memory = i.get_memory(&mut store, "memory").context("memory")?;
        let abi = i.get_typed_func::<(), u32>(&mut store, "abi_version")?;
        ensure!(abi.call(&mut store, ())? == 1, "wrong ABI version");
        let init = i.get_typed_func::<(u32, u32), u32>(&mut store, "init")?;
        ensure!(init.call(&mut store, (0, 0))? == 0, "init failed");
        Ok(Self {
            memory,
            tick: i.get_typed_func(&mut store, "tick")?,
            input: i.get_typed_func(&mut store, "input_ptr")?,
            output: i.get_typed_func(&mut store, "output_ptr")?,
            len: i.get_typed_func(&mut store, "output_len")?,
            store,
            world: World::default(),
            buffer: vec![],
            materials: p.materials.len(),
        })
    }
    fn pointers(&mut self) -> Result<(usize, usize)> {
        Ok((
            self.input.call(&mut self.store, ())? as usize,
            self.output.call(&mut self.store, ())? as usize,
        ))
    }
    pub fn step(&mut self, t: u32, buttons: u32) -> Result<&[u8]> {
        self.store.set_fuel(FUEL)?;
        let (a, b) = self.pointers()?;
        bounds(a, b, 8, self.memory.data_size(&self.store))?;
        self.memory.write(&mut self.store, a, &input(buttons))?;
        ensure!(
            self.tick.call(&mut self.store, t)? == 0,
            "guest rejected tick"
        );
        let n = self.len.call(&mut self.store, ())? as usize;
        ensure!(self.pointers()? == (a, b), "buffers moved during tick");
        bounds(a, b, n, self.memory.data_size(&self.store))?;
        self.buffer.resize(n, 0);
        self.memory.read(&self.store, b, &mut self.buffer)?;
        self.world
            .apply(&self.buffer, self.materials)
            .map_err(anyhow::Error::msg)?;
        Ok(&self.buffer)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fuel_interrupts_non_returning_tick() {
        // Small wasm32 fixture with a bounded memory and a tick containing loop { br 0 }.
        let wasm = [
            b"\0asm\x01\0\0\0".as_slice(),
            b"\x01\x10\x03\x60\0\x01\x7f\x60\x02\x7f\x7f\x01\x7f\x60\x01\x7f\x01\x7f",
            b"\x03\x07\x06\0\x01\0\0\0\x02",
            b"\x05\x04\x01\x01\x01\x01",
            b"\x07\x4c\x07\x06memory\x02\0\x0babi_version\0\0\x04init\0\x01",
            b"\x09input_ptr\0\x02\x0aoutput_ptr\0\x03\x0aoutput_len\0\x04\x04tick\0\x05",
            b"\x0a\x23\x06\x04\0\x41\x01\x0b\x04\0\x41\0\x0b\x04\0\x41\0\x0b",
            b"\x04\0\x41\x20\x0b\x04\0\x41\x08\x0b\x08\0\x03\x40\x0c\0\x0b\0\x0b",
        ]
        .concat();
        let mut g = Guest::new(&super::super::package::Package {
            title: String::new(),
            materials: vec![],
            module: compile(&wasm).unwrap(),
        })
        .unwrap();
        let error = g.step(0, 0).unwrap_err();
        assert_eq!(error.downcast_ref::<Trap>(), Some(&Trap::OutOfFuel));
        assert_eq!(g.world.instances().len(), 0);
    }
    #[test]
    fn ranges() {
        assert!(bounds(0, 32, 8, 40).is_ok());
        for (a, b, n) in [
            (4, 32, 8),
            (8, 0, 12),
            (1, 32, 8),
            (0, 32, 9),
            (0, usize::MAX, 8),
            (0, 32, usize::MAX),
        ] {
            assert!(bounds(a, b, n, 40).is_err());
        }
    }
    #[test]
    fn no_start_or_unbounded_memory() {
        for suffix in [&[8, 1, 0][..], &[5, 3, 1, 0, 1][..]] {
            let err = compile(&[b"\0asm\x01\0\0\0".as_slice(), suffix].concat())
                .err()
                .unwrap();
            assert!(err.to_string().contains("forbidden") || err.to_string().contains("bounded"));
        }
    }
}
