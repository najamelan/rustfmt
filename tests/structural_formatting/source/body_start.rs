//@ rustfmt-config: structural_formatting.toml

// No blank line to start a body.
//
fn body_start()
{

	let x = 1;

	spawn( async move
	{

		let y = x + 1;
		process(y);

	}).await;
}


// Inner attributes are followed by 1 blank line.
//
fn inner_attrs()
{

	#![ allow( clippy::await_holding_lock ) ]
	let x = 1;
}
