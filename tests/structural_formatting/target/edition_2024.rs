//@ rustfmt-config: structural_formatting.toml
//@ rustfmt-edition: 2024
//
// Edition 2024 (style edition 2024): an `if` / `else` that is the value of its block is formatted
// like a statement, on at least 2 lines, as in edition 2021.
fn a()
{
	match self
	{
		Sender::Bounded { tx, .. } =>
		{
			if tx.is_closed() { Poll::Ready( Err( ErrorKind::Closed.into() ) ) }
			else              { Poll::Ready( Ok ( ()                       ) ) }
		}
	}
}


fn b() -> Color
{
	if self.is_dark() { self.invert() }
	else              { self          }
}


fn c()
{
	if pending { Poll::Pending }
	else       { Ok(()).into() }
}


async fn d()
{
	if msg.remote { self.pharos.send( PeerEvent::ClosedByRemote ).await.expect( "pharos not closed" ) }
	else          { self.pharos.send( PeerEvent::Closed         ).await.expect( "pharos not closed" ) }
}


fn e()
{
	if msg.0 % 2 == 0 { panic!(); }

	if self.closed { return; }
}


fn f()
{
	if self.name.is_empty()
	{
		write!( f, "{}: id={}", self.type_name(), self.id )
	}

	else
	{
		write!( f, "{}: id={}, name={}", self.type_name(), self.id, self.name )
	}
}



fn g()
{
	if let Some(i) = self.free_slots.pop()
	{
		self.observers[i] = Some( sender );
	}

	else
	{
		self.observers.push( Some(sender) );
	}


	let x = if a { b } else { c };

	if a == 1      { one()   }
	else if a == 2 { two()   }
	else           { other() }
}



// A closure whose body is an `if` / `else` gets a block, so the `if` / `else` has its 2 lines,
// unless the closure is in a line that aligns with its neighbours.
//
fn closure_branches()
{
	foo();

	let display = move ||
	{
		if error.get() == "" { "none"  }
		else                 { "block" }
	};

	bar();
}
