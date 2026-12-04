use std::{
    io::{self, Read, Write},
    net::{SocketAddr, TcpStream},
    time::{Duration, Instant},
};

pub(super) struct DeadlineStream {
    socket: TcpStream,
    end: Instant,
}

impl DeadlineStream {
    pub(super) fn connect(
        address: SocketAddr,
        connect: Duration,
        total: Duration,
    ) -> io::Result<Self> {
        let end = Instant::now() + total;
        let socket = TcpStream::connect_timeout(&address, connect.min(total))?;
        Ok(Self { socket, end })
    }

    fn remaining(&self) -> io::Result<Duration> {
        self.end
            .checked_duration_since(Instant::now())
            .filter(|d| !d.is_zero())
            .ok_or_else(|| io::Error::new(io::ErrorKind::TimedOut, "Hookens tidsgräns passerades"))
    }
}

impl Read for DeadlineStream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.socket.set_read_timeout(Some(self.remaining()?))?;
        self.socket.read(buf)
    }
}

impl Write for DeadlineStream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.socket.set_write_timeout(Some(self.remaining()?))?;
        self.socket.write(buf)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.socket.flush()
    }
}
